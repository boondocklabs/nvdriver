// SPDX-License-Identifier: MIT
//! Distributed CUDA transformer training with a direct PCIe BAR1 ring reduction.
//! Build: rustc --edition=2024 -O tools/cuda_ddp_training_parity.rs -o target/hardware-hello/cuda-ddp-training-parity

mod cuda_training_probe;
mod cuda_uvm_probe;

use cuda_training_probe::*;
use cuda_uvm_probe::{
    argument, entry_points, Context, Device, DevicePtr, Function, Library, Module, Status, Stream,
};
use std::{
    ffi::{c_char, c_void, CStr},
    process::ExitCode,
    ptr,
};

const MAX_GPUS: usize = 16;
const BATCH: i32 = 16;
const MODEL: i32 = 256;
const FF: i32 = 512;
const CLASSES: i32 = 32;
const STEPS: usize = 8;
const PARAMS: usize = 10;
const COUNTS: [i32; PARAMS] = [
    MODEL * FF,
    FF,
    FF * MODEL,
    MODEL,
    MODEL * CLASSES,
    CLASSES,
    MODEL,
    MODEL,
    MODEL,
    MODEL,
];
const DECAY: [f32; PARAMS] = [1e-2, 0.0, 1e-2, 0.0, 1e-2, 0.0, 0.0, 0.0, 0.0, 0.0];

const TRAINING_SOURCE: &CStr =
    cr#"__device__ __forceinline__ unsigned short f32_to_f16_bits(float x) {
    unsigned short h;
    asm("cvt.rn.f16.f32 %0, %1;" : "=h"(h) : "f"(x));
    return h;
}
__device__ __forceinline__ float f16_to_f32_bits(unsigned short h) {
    float x;
    asm("cvt.f32.f16 %0, %1;" : "=f"(x) : "h"(h));
    return x;
}

extern "C" __global__ void cast_f32_to_f16(const float *in, unsigned short *out, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) out[i] = f32_to_f16_bits(in[i]);
}

extern "C" __global__ void layernorm_fwd(
    const float *x, const float *gamma, const float *beta,
    float *y, float *mean_out, float *rstd_out, int B, int D, float eps
) {
    int b = blockIdx.x;
    if (b >= B) return;
    int tid = threadIdx.x;
    __shared__ float sdata[256];
    const float *row = x + b * D;
    float sum = 0.0f;
    for (int i = tid; i < D; i += blockDim.x) sum += row[i];
    sdata[tid] = sum;
    __syncthreads();
    for (int s = blockDim.x >> 1; s > 0; s >>= 1) {
        if (tid < s) sdata[tid] += sdata[tid + s];
        __syncthreads();
    }
    float mean = sdata[0] / (float)D;
    __syncthreads();
    float vsum = 0.0f;
    for (int i = tid; i < D; i += blockDim.x) {
        float d = row[i] - mean;
        vsum += d * d;
    }
    sdata[tid] = vsum;
    __syncthreads();
    for (int s = blockDim.x >> 1; s > 0; s >>= 1) {
        if (tid < s) sdata[tid] += sdata[tid + s];
        __syncthreads();
    }
    float rstd = rsqrtf(sdata[0] / (float)D + eps);
    if (tid == 0) {
        mean_out[b] = mean;
        rstd_out[b] = rstd;
    }
    float *yrow = y + b * D;
    for (int i = tid; i < D; i += blockDim.x) {
        float norm = (row[i] - mean) * rstd;
        yrow[i] = norm * gamma[i] + beta[i];
    }
}

extern "C" __global__ void layernorm_bwd_dx(
    const float *dy, const float *x, const float *mean_in, const float *rstd_in,
    const float *gamma, float *dx, int B, int D
) {
    int b = blockIdx.x;
    if (b >= B) return;
    int tid = threadIdx.x;
    __shared__ float s1[256];
    __shared__ float s2[256];
    const float *xrow = x + b * D;
    const float *dyrow = dy + b * D;
    float mean = mean_in[b];
    float rstd = rstd_in[b];
    float sum1 = 0.0f, sum2 = 0.0f;
    for (int i = tid; i < D; i += blockDim.x) {
        float xhat = (xrow[i] - mean) * rstd;
        float g = dyrow[i] * gamma[i];
        sum1 += g;
        sum2 += g * xhat;
    }
    s1[tid] = sum1;
    s2[tid] = sum2;
    __syncthreads();
    for (int s = blockDim.x >> 1; s > 0; s >>= 1) {
        if (tid < s) {
            s1[tid] += s1[tid + s];
            s2[tid] += s2[tid + s];
        }
        __syncthreads();
    }
    float mean_g = s1[0] / (float)D;
    float mean_gx = s2[0] / (float)D;
    float *dxrow = dx + b * D;
    for (int i = tid; i < D; i += blockDim.x) {
        float xhat = (xrow[i] - mean) * rstd;
        float g = dyrow[i] * gamma[i];
        dxrow[i] = (g - mean_g - xhat * mean_gx) * rstd;
    }
}

extern "C" __global__ void layernorm_bwd_dgamma_dbeta(
    const float *dy, const float *x, const float *mean_in, const float *rstd_in,
    float *dgamma, float *dbeta, int B, int D
) {
    int d = blockIdx.x * blockDim.x + threadIdx.x;
    if (d >= D) return;
    float sg = 0.0f, sb = 0.0f;
    for (int b = 0; b < B; b++) {
        float xhat = (x[b * D + d] - mean_in[b]) * rstd_in[b];
        float g = dy[b * D + d];
        sg += g * xhat;
        sb += g;
    }
    dgamma[d] = sg;
    dbeta[d] = sb;
}

extern "C" __global__ void add_bias_gelu_fwd(
    const float *in, const float *bias, float *pre_out, float *out, int B, int F
) {
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    int total = B * F;
    if (idx >= total) return;
    float x = in[idx] + bias[idx % F];
    pre_out[idx] = x;
    const float k = 0.7978845608f;
    float c = k * (x + 0.044715f * x * x * x);
    float t = tanhf(c);
    out[idx] = 0.5f * x * (1.0f + t);
}

extern "C" __global__ void gelu_bwd(
    const float *dout, const float *pre_in, float *dpre_out, int n
) {
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n) return;
    float x = pre_in[idx];
    const float k = 0.7978845608f;
    float x2 = x * x;
    float c = k * (x + 0.044715f * x * x2);
    float t = tanhf(c);
    float sech2 = 1.0f - t * t;
    float dc_dx = k * (1.0f + 0.134145f * x2);
    float dgelu = 0.5f * (1.0f + t) + 0.5f * x * sech2 * dc_dx;
    dpre_out[idx] = dout[idx] * dgelu;
}

extern "C" __global__ void add_residual_bias(
    const float *x, const float *h, const float *bias, float *out, int B, int D
) {
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= B * D) return;
    out[idx] = x[idx] + h[idx] + bias[idx % D];
}

extern "C" __global__ void add_bias_inplace(float *y, const float *bias, int B, int C) {
    int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= B * C) return;
    y[idx] += bias[idx % C];
}

extern "C" __global__ void reduce_bias_grad(const float *dy, float *db, int B, int C) {
    int c = blockIdx.x * blockDim.x + threadIdx.x;
    if (c >= C) return;
    float s = 0.0f;
    for (int b = 0; b < B; b++) s += dy[b * C + c];
    db[c] = s;
}

extern "C" __global__ void softmax_ce_fwd_bwd(
    const float *logits, const int *targets, float *dlogits, float *sample_loss, int B, int C
) {
    int b = blockIdx.x;
    if (b >= B) return;
    int tid = threadIdx.x;
    if (tid >= C) return;
    __shared__ float smax[64];
    __shared__ float ssum[64];
    float val = logits[b * C + tid];
    smax[tid] = val;
    __syncthreads();
    for (int s = C >> 1; s > 0; s >>= 1) {
        if (tid < s && smax[tid + s] > smax[tid]) smax[tid] = smax[tid + s];
        __syncthreads();
    }
    float m = smax[0];
    float e = expf(val - m);
    ssum[tid] = e;
    __syncthreads();
    for (int s = C >> 1; s > 0; s >>= 1) {
        if (tid < s) ssum[tid] += ssum[tid + s];
        __syncthreads();
    }
    float denom = ssum[0];
    float prob = e / denom;
    int tgt = targets[b];
    if (tid == tgt) {
        sample_loss[b] = -logf(fmaxf(prob, 1e-12f));
    }
    float target_ind = (tid == tgt) ? 1.0f : 0.0f;
    dlogits[b * C + tid] = (prob - target_ind) / (float)B;
}

extern "C" __global__ void mean_loss_kernel(const float *sample_loss, float *loss_out, int B) {
    if (threadIdx.x == 0 && blockIdx.x == 0) {
        float s = 0.0f;
        for (int b = 0; b < B; b++) s += sample_loss[b];
        loss_out[0] = s / (float)B;
    }
}

extern "C" __global__ void p2p_ring_add_f32(
    const float *local_grad, const float *peer_buf, float *out,
    int offset, int count, float scale
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < count) {
        int idx = offset + i;
        out[idx] = (local_grad[idx] + peer_buf[idx]) * scale;
    }
}

extern "C" __global__ void p2p_ring_copy_f32(
    const float *peer_buf, float *out, int offset, int count
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < count) {
        int idx = offset + i;
        out[idx] = peer_buf[idx];
    }
}

extern "C" __global__ void adamw_step(
    float *w, const float *g, float *m, float *v, const int *step_ptr,
    int n, float lr, float beta1, float beta2, float eps, float wd
) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= n) return;
    int step = step_ptr[0];
    float gi = g[i];
    float mi = beta1 * m[i] + (1.0f - beta1) * gi;
    float vi = beta2 * v[i] + (1.0f - beta2) * gi * gi;
    m[i] = mi;
    v[i] = vi;
    float bc1 = 1.0f - powf(beta1, (float)step);
    float bc2 = 1.0f - powf(beta2, (float)step);
    float mhat = mi / bc1;
    float vhat = vi / bc2;
    float wi = w[i];
    wi -= lr * wd * wi;
    wi -= lr * mhat / (sqrtf(vhat) + eps);
    w[i] = wi;
}

extern "C" __global__ void inc_step_kernel(int *step_ptr) {
    if (threadIdx.x == 0 && blockIdx.x == 0) {
        step_ptr[0] += 1;
    }
}
"#;

entry_points! {
    Driver {
        init: fn(u32) = c"cuInit";
        count: fn(*mut i32) = c"cuDeviceGetCount";
        device: fn(*mut Device, i32) = c"cuDeviceGet";
        device_attribute: fn(*mut i32, i32, Device) = c"cuDeviceGetAttribute";
        create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        destroy: fn(Context) = c"cuCtxDestroy_v2";
        select: fn(Context) = c"cuCtxSetCurrent";
        can_peer: fn(*mut i32, Device, Device) = c"cuDeviceCanAccessPeer";
        enable_peer: fn(Context, u32) = c"cuCtxEnablePeerAccess";
        disable_peer: fn(Context) = c"cuCtxDisablePeerAccess";
        alloc: fn(*mut DevicePtr, usize) = c"cuMemAlloc_v2";
        free: fn(DevicePtr) = c"cuMemFree_v2";
        memset: fn(DevicePtr, u32, usize) = c"cuMemsetD32_v2";
        upload: fn(DevicePtr, *const c_void, usize) = c"cuMemcpyHtoD_v2";
        download: fn(*mut c_void, DevicePtr, usize) = c"cuMemcpyDtoH_v2";
        module: fn(*mut Module, *const c_void) = c"cuModuleLoadData";
        unload: fn(Module) = c"cuModuleUnload";
        function: fn(*mut Function, Module, *const c_char) = c"cuModuleGetFunction";
        stream_create: fn(*mut Stream, u32) = c"cuStreamCreate";
        stream_destroy: fn(Stream) = c"cuStreamDestroy_v2";
        stream_sync: fn(Stream) = c"cuStreamSynchronize";
    }
}

#[derive(Default)]
struct Buffers {
    d_x: DevicePtr,
    d_targets: DevicePtr,
    d_step: DevicePtr,
    d_sample_loss: DevicePtr,
    d_loss: DevicePtr,
    d_params: [DevicePtr; PARAMS],
    d_grads: [DevicePtr; PARAMS],
    d_grads_acc: [DevicePtr; PARAMS],
    d_grads_avg: [DevicePtr; PARAMS],
    d_m: [DevicePtr; PARAMS],
    d_v: [DevicePtr; PARAMS],
    d_w1_h: DevicePtr,
    d_w2_h: DevicePtr,
    d_w3_h: DevicePtr,
    d_x_ln1: DevicePtr,
    d_x_ln1_h: DevicePtr,
    d_mean1: DevicePtr,
    d_rstd1: DevicePtr,
    d_h1_raw: DevicePtr,
    d_h1_pre: DevicePtr,
    d_h1: DevicePtr,
    d_h1_h: DevicePtr,
    d_h2_raw: DevicePtr,
    d_res: DevicePtr,
    d_x_ln2: DevicePtr,
    d_x_ln2_h: DevicePtr,
    d_mean2: DevicePtr,
    d_rstd2: DevicePtr,
    d_logits: DevicePtr,
    d_dlogits: DevicePtr,
    d_dlogits_h: DevicePtr,
    d_dx_ln2: DevicePtr,
    d_dres: DevicePtr,
    d_dres_h: DevicePtr,
    d_dh1: DevicePtr,
    d_dh1_pre: DevicePtr,
    d_dh1_pre_h: DevicePtr,
    d_dx_ln1: DevicePtr,
    d_dx: DevicePtr,
}

#[derive(Default)]
struct Kernels {
    fn_cast_f32_f16: Function,
    fn_ln_fwd: Function,
    fn_ln_bwd_dx: Function,
    fn_ln_bwd_dg: Function,
    fn_bias_gelu_fwd: Function,
    fn_gelu_bwd: Function,
    fn_res_bias: Function,
    fn_add_bias: Function,
    fn_reduce_bias: Function,
    fn_softmax_ce: Function,
    fn_mean_loss: Function,
    fn_p2p_ring_add: Function,
    fn_p2p_ring_copy: Function,
    fn_adamw: Function,
    fn_inc_step: Function,
}

struct Worker<'a> {
    device: Device,
    context: Context,
    module: Module,
    compute: Compute<'a>,
    kernels: Kernels,
    buffers: Buffers,
}

impl<'a> Worker<'a> {
    fn new(driver: &Driver, launch: &'a Launch, matmul: &'a Matmul, ordinal: i32) -> Self {
        let mut device = 0;
        let mut context = ptr::null_mut();
        unsafe {
            cu!((driver.device)(&mut device, ordinal));
            cu!((driver.create)(&mut context, 0, device));
        }
        Self {
            device,
            context,
            module: ptr::null_mut(),
            compute: Compute {
                launch,
                blas: matmul,
                stream: ptr::null_mut(),
                handle: ptr::null_mut(),
            },
            kernels: Kernels::default(),
            buffers: Buffers::default(),
        }
    }

    fn select(&self, driver: &Driver) {
        unsafe { cu!((driver.select)(self.context)) };
    }

    fn synchronize(&self, driver: &Driver) {
        self.select(driver);
        unsafe { cu!((driver.stream_sync)(self.compute.stream)) };
    }

    fn cast(&self, mut input: DevicePtr, mut output: DevicePtr, mut count: i32) {
        self.compute.launch_1d(
            self.kernels.fn_cast_f32_f16,
            count,
            &mut [
                argument(&mut input),
                argument(&mut output),
                argument(&mut count),
            ],
        );
    }

    fn adamw(&mut self) {
        let (mut lr, mut beta1, mut beta2, mut eps) = (3e-3_f32, 0.9_f32, 0.999_f32, 1e-8_f32);
        let mut step = self.buffers.d_step;
        for (param, (mut count, mut decay)) in COUNTS.into_iter().zip(DECAY).enumerate() {
            self.compute.launch_1d(
                self.kernels.fn_adamw,
                count,
                &mut [
                    argument(&mut self.buffers.d_params[param]),
                    argument(&mut self.buffers.d_grads_avg[param]),
                    argument(&mut self.buffers.d_m[param]),
                    argument(&mut self.buffers.d_v[param]),
                    argument(&mut step),
                    argument(&mut count),
                    argument(&mut lr),
                    argument(&mut beta1),
                    argument(&mut beta2),
                    argument(&mut eps),
                    argument(&mut decay),
                ],
            );
        }
        self.compute
            .launch(self.kernels.fn_inc_step, 1, 1, &mut [argument(&mut step)]);
    }

    fn close(&self, driver: &Driver, blas: &Blas, teardown: &mut Teardown) {
        // Never free a worker's allocations through another worker's context.
        unsafe {
            if teardown.record((driver.select)(self.context), "cuCtxSetCurrent") {
                teardown.record((blas.destroy)(self.compute.handle), "cublasDestroy");
                teardown.record(
                    (driver.stream_destroy)(self.compute.stream),
                    "cuStreamDestroy",
                );
                teardown.record((driver.unload)(self.module), "cuModuleUnload");
                free_buffers(driver, &self.buffers, teardown);
            }
            teardown.record((driver.destroy)(self.context), "cuCtxDestroy");
        }
    }
}
fn forward_backward(w: &mut Worker<'_>) {
    let (mut b, mut d, mut f, mut c) = (BATCH, MODEL, FF, CLASSES);
    let mut ln_eps = 1e-5f32;

    /* 1. LayerNorm 1 forward */
    {
        let mut args = [
            argument(&mut w.buffers.d_x),
            argument(&mut w.buffers.d_params[6]),
            argument(&mut w.buffers.d_params[7]),
            argument(&mut w.buffers.d_x_ln1),
            argument(&mut w.buffers.d_mean1),
            argument(&mut w.buffers.d_rstd1),
            argument(&mut b),
            argument(&mut d),
            argument(&mut ln_eps),
        ];
        w.compute
            .launch(w.kernels.fn_ln_fwd, b as u32, 256, &mut args);
    }

    /* 2. Cast X_ln1 & W1 to FP16, then Tensor Core GEMM: H1_raw[b, f] = X_ln1_h @ W1_h */
    w.cast(w.buffers.d_x_ln1, w.buffers.d_x_ln1_h, b * d);
    w.cast(w.buffers.d_params[0], w.buffers.d_w1_h, d * f);
    w.compute.gemm_forward(
        w.buffers.d_x_ln1_h,
        w.buffers.d_w1_h,
        w.buffers.d_h1_raw,
        b,
        f,
        d,
    );

    /* 3. Add bias1 + GELU forward */
    {
        let mut args = [
            argument(&mut w.buffers.d_h1_raw),
            argument(&mut w.buffers.d_params[1]),
            argument(&mut w.buffers.d_h1_pre),
            argument(&mut w.buffers.d_h1),
            argument(&mut b),
            argument(&mut f),
        ];
        w.compute
            .launch_1d(w.kernels.fn_bias_gelu_fwd, b * f, &mut args);
    }

    /* 4. Cast H1 & W2 to FP16, then Tensor Core GEMM: H2_raw[b, d] = H1_h @ W2_h */
    w.cast(w.buffers.d_h1, w.buffers.d_h1_h, b * f);
    w.cast(w.buffers.d_params[2], w.buffers.d_w2_h, f * d);
    w.compute.gemm_forward(
        w.buffers.d_h1_h,
        w.buffers.d_w2_h,
        w.buffers.d_h2_raw,
        b,
        d,
        f,
    );

    /* 5. Residual + bias2: Res = X + H2_raw + b2 */
    {
        let mut args = [
            argument(&mut w.buffers.d_x),
            argument(&mut w.buffers.d_h2_raw),
            argument(&mut w.buffers.d_params[3]),
            argument(&mut w.buffers.d_res),
            argument(&mut b),
            argument(&mut d),
        ];
        w.compute.launch_1d(w.kernels.fn_res_bias, b * d, &mut args);
    }

    /* 6. LayerNorm 2 forward */
    {
        let mut args = [
            argument(&mut w.buffers.d_res),
            argument(&mut w.buffers.d_params[8]),
            argument(&mut w.buffers.d_params[9]),
            argument(&mut w.buffers.d_x_ln2),
            argument(&mut w.buffers.d_mean2),
            argument(&mut w.buffers.d_rstd2),
            argument(&mut b),
            argument(&mut d),
            argument(&mut ln_eps),
        ];
        w.compute
            .launch(w.kernels.fn_ln_fwd, b as u32, 256, &mut args);
    }

    /* 7. Cast X_ln2 & W3 to FP16, then Tensor Core GEMM: Logits[b, c] = X_ln2_h @ W3_h + b3 */
    w.cast(w.buffers.d_x_ln2, w.buffers.d_x_ln2_h, b * d);
    w.cast(w.buffers.d_params[4], w.buffers.d_w3_h, d * c);
    w.compute.gemm_forward(
        w.buffers.d_x_ln2_h,
        w.buffers.d_w3_h,
        w.buffers.d_logits,
        b,
        c,
        d,
    );
    {
        let mut args = [
            argument(&mut w.buffers.d_logits),
            argument(&mut w.buffers.d_params[5]),
            argument(&mut b),
            argument(&mut c),
        ];
        w.compute.launch_1d(w.kernels.fn_add_bias, b * c, &mut args);
    }

    /* 8. Softmax + Cross-Entropy loss & dLogits */
    {
        let mut args = [
            argument(&mut w.buffers.d_logits),
            argument(&mut w.buffers.d_targets),
            argument(&mut w.buffers.d_dlogits),
            argument(&mut w.buffers.d_sample_loss),
            argument(&mut b),
            argument(&mut c),
        ];
        w.compute
            .launch(w.kernels.fn_softmax_ce, b as u32, c as u32, &mut args);
    }
    {
        let mut args = [
            argument(&mut w.buffers.d_sample_loss),
            argument(&mut w.buffers.d_loss),
            argument(&mut b),
        ];
        w.compute.launch(w.kernels.fn_mean_loss, 1, 1, &mut args);
    }

    /* 9. Backward through Classifier Head */
    {
        let mut args = [
            argument(&mut w.buffers.d_dlogits),
            argument(&mut w.buffers.d_grads[5]),
            argument(&mut b),
            argument(&mut c),
        ];
        w.compute.launch_1d(w.kernels.fn_reduce_bias, c, &mut args);
    }
    w.cast(w.buffers.d_dlogits, w.buffers.d_dlogits_h, b * c);
    w.compute.gemm_weight_gradient(
        w.buffers.d_x_ln2_h,
        w.buffers.d_dlogits_h,
        w.buffers.d_grads[4],
        b,
        c,
        d,
    );
    w.compute.gemm_activation_gradient(
        w.buffers.d_dlogits_h,
        w.buffers.d_w3_h,
        w.buffers.d_dx_ln2,
        b,
        c,
        d,
    );

    /* 10. Backward through LayerNorm 2 */
    {
        let mut args = [
            argument(&mut w.buffers.d_dx_ln2),
            argument(&mut w.buffers.d_res),
            argument(&mut w.buffers.d_mean2),
            argument(&mut w.buffers.d_rstd2),
            argument(&mut w.buffers.d_params[8]),
            argument(&mut w.buffers.d_dres),
            argument(&mut b),
            argument(&mut d),
        ];
        w.compute
            .launch(w.kernels.fn_ln_bwd_dx, b as u32, 256, &mut args);
    }
    {
        let mut args = [
            argument(&mut w.buffers.d_dx_ln2),
            argument(&mut w.buffers.d_res),
            argument(&mut w.buffers.d_mean2),
            argument(&mut w.buffers.d_rstd2),
            argument(&mut w.buffers.d_grads[8]),
            argument(&mut w.buffers.d_grads[9]),
            argument(&mut b),
            argument(&mut d),
        ];
        w.compute.launch_1d(w.kernels.fn_ln_bwd_dg, d, &mut args);
    }

    /* 11. Backward through FFN Layer 2 */
    {
        let mut args = [
            argument(&mut w.buffers.d_dres),
            argument(&mut w.buffers.d_grads[3]),
            argument(&mut b),
            argument(&mut d),
        ];
        w.compute.launch_1d(w.kernels.fn_reduce_bias, d, &mut args);
    }
    w.cast(w.buffers.d_dres, w.buffers.d_dres_h, b * d);
    w.compute.gemm_weight_gradient(
        w.buffers.d_h1_h,
        w.buffers.d_dres_h,
        w.buffers.d_grads[2],
        b,
        d,
        f,
    );
    w.compute.gemm_activation_gradient(
        w.buffers.d_dres_h,
        w.buffers.d_w2_h,
        w.buffers.d_dh1,
        b,
        d,
        f,
    );

    /* 12. Backward through GELU + FFN Layer 1 */
    {
        let mut n = b * f;
        let mut args = [
            argument(&mut w.buffers.d_dh1),
            argument(&mut w.buffers.d_h1_pre),
            argument(&mut w.buffers.d_dh1_pre),
            argument(&mut n),
        ];
        w.compute.launch_1d(w.kernels.fn_gelu_bwd, n, &mut args);
    }
    {
        let mut args = [
            argument(&mut w.buffers.d_dh1_pre),
            argument(&mut w.buffers.d_grads[1]),
            argument(&mut b),
            argument(&mut f),
        ];
        w.compute.launch_1d(w.kernels.fn_reduce_bias, f, &mut args);
    }
    w.cast(w.buffers.d_dh1_pre, w.buffers.d_dh1_pre_h, b * f);
    w.compute.gemm_weight_gradient(
        w.buffers.d_x_ln1_h,
        w.buffers.d_dh1_pre_h,
        w.buffers.d_grads[0],
        b,
        f,
        d,
    );
    w.compute.gemm_activation_gradient(
        w.buffers.d_dh1_pre_h,
        w.buffers.d_w1_h,
        w.buffers.d_dx_ln1,
        b,
        f,
        d,
    );

    /* 13. Backward through LayerNorm 1 */
    {
        let mut args = [
            argument(&mut w.buffers.d_dx_ln1),
            argument(&mut w.buffers.d_x),
            argument(&mut w.buffers.d_mean1),
            argument(&mut w.buffers.d_rstd1),
            argument(&mut w.buffers.d_params[6]),
            argument(&mut w.buffers.d_dx),
            argument(&mut b),
            argument(&mut d),
        ];
        w.compute
            .launch(w.kernels.fn_ln_bwd_dx, b as u32, 256, &mut args);
    }
    {
        let mut args = [
            argument(&mut w.buffers.d_dx_ln1),
            argument(&mut w.buffers.d_x),
            argument(&mut w.buffers.d_mean1),
            argument(&mut w.buffers.d_rstd1),
            argument(&mut w.buffers.d_grads[6]),
            argument(&mut w.buffers.d_grads[7]),
            argument(&mut b),
            argument(&mut d),
        ];
        w.compute.launch_1d(w.kernels.fn_ln_bwd_dg, d, &mut args);
    }
}

fn allocate(driver: &Driver, data: &mut Buffers) {
    let (b, d, f, c) = (
        BATCH as usize,
        MODEL as usize,
        FF as usize,
        CLASSES as usize,
    );
    unsafe {
        for (output, bytes) in [
            (&mut data.d_x, b * d * size_of::<f32>()),
            (&mut data.d_targets, b * size_of::<i32>()),
            (&mut data.d_step, size_of::<i32>()),
            (&mut data.d_sample_loss, b * size_of::<f32>()),
            (&mut data.d_loss, size_of::<f32>()),
        ] {
            cu!((driver.alloc)(output, bytes));
        }

        for (i, count) in COUNTS.into_iter().enumerate() {
            let count = count as usize;
            for output in [
                &mut data.d_params[i],
                &mut data.d_grads[i],
                &mut data.d_grads_acc[i],
                &mut data.d_grads_avg[i],
                &mut data.d_m[i],
                &mut data.d_v[i],
            ] {
                cu!((driver.alloc)(output, count * size_of::<f32>()));
            }
            cu!((driver.memset)(data.d_m[i], 0, count));
            cu!((driver.memset)(data.d_v[i], 0, count));
        }

        for (output, bytes) in [
            (&mut data.d_w1_h, d * f * size_of::<u16>()),
            (&mut data.d_w2_h, f * d * size_of::<u16>()),
            (&mut data.d_w3_h, d * c * size_of::<u16>()),
            (&mut data.d_x_ln1, b * d * size_of::<f32>()),
            (&mut data.d_x_ln1_h, b * d * size_of::<u16>()),
            (&mut data.d_mean1, b * size_of::<f32>()),
            (&mut data.d_rstd1, b * size_of::<f32>()),
            (&mut data.d_h1_raw, b * f * size_of::<f32>()),
            (&mut data.d_h1_pre, b * f * size_of::<f32>()),
            (&mut data.d_h1, b * f * size_of::<f32>()),
            (&mut data.d_h1_h, b * f * size_of::<u16>()),
            (&mut data.d_h2_raw, b * d * size_of::<f32>()),
            (&mut data.d_res, b * d * size_of::<f32>()),
            (&mut data.d_x_ln2, b * d * size_of::<f32>()),
            (&mut data.d_x_ln2_h, b * d * size_of::<u16>()),
            (&mut data.d_mean2, b * size_of::<f32>()),
            (&mut data.d_rstd2, b * size_of::<f32>()),
            (&mut data.d_logits, b * c * size_of::<f32>()),
            (&mut data.d_dlogits, b * c * size_of::<f32>()),
            (&mut data.d_dlogits_h, b * c * size_of::<u16>()),
            (&mut data.d_dx_ln2, b * d * size_of::<f32>()),
            (&mut data.d_dres, b * d * size_of::<f32>()),
            (&mut data.d_dres_h, b * d * size_of::<u16>()),
            (&mut data.d_dh1, b * f * size_of::<f32>()),
            (&mut data.d_dh1_pre, b * f * size_of::<f32>()),
            (&mut data.d_dh1_pre_h, b * f * size_of::<u16>()),
            (&mut data.d_dx_ln1, b * d * size_of::<f32>()),
            (&mut data.d_dx, b * d * size_of::<f32>()),
        ] {
            cu!((driver.alloc)(output, bytes));
        }
    }
}

fn free_buffers(driver: &Driver, data: &Buffers, teardown: &mut Teardown) {
    unsafe {
        for i in 0..PARAMS {
            for address in [
                data.d_params[i],
                data.d_grads[i],
                data.d_grads_acc[i],
                data.d_grads_avg[i],
                data.d_m[i],
                data.d_v[i],
            ] {
                teardown.record((driver.free)(address), "cuMemFree");
            }
        }
        for address in [
            data.d_x,
            data.d_targets,
            data.d_step,
            data.d_sample_loss,
            data.d_loss,
            data.d_w1_h,
            data.d_w2_h,
            data.d_w3_h,
            data.d_x_ln1,
            data.d_x_ln1_h,
            data.d_mean1,
            data.d_rstd1,
            data.d_h1_raw,
            data.d_h1_pre,
            data.d_h1,
            data.d_h1_h,
            data.d_h2_raw,
            data.d_res,
            data.d_x_ln2,
            data.d_x_ln2_h,
            data.d_mean2,
            data.d_rstd2,
            data.d_logits,
            data.d_dlogits,
            data.d_dlogits_h,
            data.d_dx_ln2,
            data.d_dres,
            data.d_dres_h,
            data.d_dh1,
            data.d_dh1_pre,
            data.d_dh1_pre_h,
            data.d_dx_ln1,
            data.d_dx,
        ] {
            teardown.record((driver.free)(address), "cuMemFree");
        }
    }
}

fn setup_worker(driver: &Driver, blas: &Blas, ptx: &[u8], worker: &mut Worker<'_>) {
    worker.select(driver);
    let kernels = &mut worker.kernels;
    unsafe {
        cu!((driver.module)(&mut worker.module, ptx.as_ptr().cast()));
        for (output, name) in [
            (&mut kernels.fn_cast_f32_f16, c"cast_f32_to_f16"),
            (&mut kernels.fn_ln_fwd, c"layernorm_fwd"),
            (&mut kernels.fn_ln_bwd_dx, c"layernorm_bwd_dx"),
            (&mut kernels.fn_ln_bwd_dg, c"layernorm_bwd_dgamma_dbeta"),
            (&mut kernels.fn_bias_gelu_fwd, c"add_bias_gelu_fwd"),
            (&mut kernels.fn_gelu_bwd, c"gelu_bwd"),
            (&mut kernels.fn_res_bias, c"add_residual_bias"),
            (&mut kernels.fn_add_bias, c"add_bias_inplace"),
            (&mut kernels.fn_reduce_bias, c"reduce_bias_grad"),
            (&mut kernels.fn_softmax_ce, c"softmax_ce_fwd_bwd"),
            (&mut kernels.fn_mean_loss, c"mean_loss_kernel"),
            (&mut kernels.fn_p2p_ring_add, c"p2p_ring_add_f32"),
            (&mut kernels.fn_p2p_ring_copy, c"p2p_ring_copy_f32"),
            (&mut kernels.fn_adamw, c"adamw_step"),
            (&mut kernels.fn_inc_step, c"inc_step_kernel"),
        ] {
            cu!((driver.function)(output, worker.module, name.as_ptr()));
        }
        cu!((driver.stream_create)(&mut worker.compute.stream, 1));
        lib!((blas.create)(&mut worker.compute.handle));
        lib!((blas.set_stream)(
            worker.compute.handle,
            worker.compute.stream
        ));
    }
    allocate(driver, &mut worker.buffers);
}

fn initialize(driver: &Driver, random: &Random, data: &Buffers, ordinal: usize) {
    let (b, d, f, c) = (
        BATCH as usize,
        MODEL as usize,
        FF as usize,
        CLASSES as usize,
    );
    unsafe {
        let mut weights = ptr::null_mut();
        lib!((random.create)(&mut weights, 161));
        lib!((random.seed)(weights, 20261126));
        for (index, count, deviation) in
            [(0, d * f, 0.0625), (2, f * d, 0.0442), (4, d * c, 0.0625)]
        {
            lib!((random.normal)(
                weights,
                device_mut(data.d_params[index]),
                count,
                0.0,
                deviation
            ));
        }
        lib!((random.destroy)(weights));

        let mut input = ptr::null_mut();
        lib!((random.create)(&mut input, 161));
        lib!((random.seed)(input, 202611260 + ordinal as u64));
        lib!((random.normal)(
            input,
            device_mut(data.d_x),
            b * d,
            0.0,
            1.0
        ));
        lib!((random.destroy)(input));

        for (index, count) in [(1, f), (3, d), (5, c), (7, d), (9, d)] {
            cu!((driver.memset)(data.d_params[index], 0, count));
        }
        let ones = [1.0f32; MODEL as usize];
        for index in [6, 8] {
            cu!((driver.upload)(
                data.d_params[index],
                ones.as_ptr().cast(),
                size_of_val(&ones)
            ));
        }
        let targets: [i32; BATCH as usize] =
            std::array::from_fn(|i| (i + ordinal * 7) as i32 % CLASSES);
        cu!((driver.upload)(
            data.d_targets,
            targets.as_ptr().cast(),
            size_of_val(&targets)
        ));
        let step = 1i32;
        cu!((driver.upload)(
            data.d_step,
            ptr::from_ref(&step).cast(),
            size_of_val(&step)
        ));
    }
}

fn neighbors(index: usize, count: usize) -> impl Iterator<Item = usize> {
    let next = (index + 1) % count;
    let previous = (index + count - 1) % count;
    std::iter::once(next).chain((next != previous).then_some(previous))
}

fn enable_ring(driver: &Driver, workers: &[Worker<'_>]) -> bool {
    for (index, worker) in workers.iter().enumerate() {
        for (link, peer) in neighbors(index, workers.len()).enumerate() {
            let mut possible = 0;
            unsafe {
                cu!((driver.can_peer)(
                    &mut possible,
                    worker.device,
                    workers[peer].device
                ));
                if possible == 0 {
                    eprintln!("Ring P2P unavailable: GPU {index} -> GPU {peer}");
                    return false;
                }
                if link == 0 {
                    worker.select(driver);
                }
                cu!((driver.enable_peer)(workers[peer].context, 0));
            }
        }
    }
    true
}

fn disable_ring(driver: &Driver, workers: &[Worker<'_>], teardown: &mut Teardown) {
    for (index, worker) in workers.iter().enumerate() {
        if !teardown.record(
            unsafe { (driver.select)(worker.context) },
            "cuCtxSetCurrent",
        ) {
            continue;
        }
        for peer in neighbors(index, workers.len()) {
            teardown.record(
                unsafe { (driver.disable_peer)(workers[peer].context) },
                "cuCtxDisablePeerAccess",
            );
        }
    }
}

#[derive(Clone, Copy)]
enum RingPhase {
    Reduce,
    Gather,
}

fn wave_for(index: usize, count: usize) -> usize {
    if count % 2 == 1 && index == count - 1 {
        2
    } else {
        index % 2
    }
}

fn gradient_ring(driver: &Driver, workers: &[Worker<'_>]) {
    let gpu_count = workers.len();
    let waves = 2 + gpu_count % 2;
    // No wave contains two neighbors, including across the wraparound edge.
    // Run reduction waves before gathering the final averaged chunks.
    for phase in [RingPhase::Reduce, RingPhase::Gather] {
        for step in 0..gpu_count - 1 {
            let last = step == gpu_count - 2;
            for wave in 0..waves {
                let participating = || {
                    workers
                        .iter()
                        .enumerate()
                        .filter(move |(index, _)| wave_for(*index, gpu_count) == wave)
                };
                for (index, local) in participating() {
                    local.select(driver);
                    let remote = &workers[(index + 1) % gpu_count];
                    let chunk = (index + step + usize::from(matches!(phase, RingPhase::Reduce)))
                        % gpu_count;
                    for (param, length) in COUNTS.into_iter().enumerate() {
                        let mut offset = length * chunk as i32 / gpu_count as i32;
                        let end = length * (chunk + 1) as i32 / gpu_count as i32;
                        let mut count = end - offset;
                        if count <= 0 {
                            continue;
                        }
                        match phase {
                            RingPhase::Reduce => {
                                let mut gradient = local.buffers.d_grads[param];
                                let mut incoming = if step == 0 {
                                    remote.buffers.d_grads[param]
                                } else {
                                    remote.buffers.d_grads_acc[param]
                                };
                                let mut output = if last {
                                    local.buffers.d_grads_avg[param]
                                } else {
                                    local.buffers.d_grads_acc[param]
                                };
                                let mut scale = if last { 1.0f32 / gpu_count as f32 } else { 1.0 };
                                local.compute.launch_1d(
                                    local.kernels.fn_p2p_ring_add,
                                    count,
                                    &mut [
                                        argument(&mut gradient),
                                        argument(&mut incoming),
                                        argument(&mut output),
                                        argument(&mut offset),
                                        argument(&mut count),
                                        argument(&mut scale),
                                    ],
                                );
                            }
                            RingPhase::Gather => {
                                let mut incoming = remote.buffers.d_grads_avg[param];
                                let mut output = local.buffers.d_grads_avg[param];
                                local.compute.launch_1d(
                                    local.kernels.fn_p2p_ring_copy,
                                    count,
                                    &mut [
                                        argument(&mut incoming),
                                        argument(&mut output),
                                        argument(&mut offset),
                                        argument(&mut count),
                                    ],
                                );
                            }
                        }
                    }
                }
                for (_, worker) in participating() {
                    worker.synchronize(driver);
                }
            }
        }
    }
}

struct Losses {
    average: [f32; STEPS],
    per_gpu: Vec<[f32; STEPS]>,
}

fn train(driver: &Driver, workers: &mut [Worker<'_>]) -> Losses {
    let mut result = Losses {
        average: [0.0; STEPS],
        per_gpu: vec![[0.0; STEPS]; workers.len()],
    };
    for step in 0..STEPS {
        for worker in workers.iter_mut() {
            worker.select(driver);
            forward_backward(worker);
        }
        let mut sum = 0.0f32;
        for (worker, losses) in workers.iter().zip(&mut result.per_gpu) {
            worker.synchronize(driver);
            unsafe {
                cu!((driver.download)(
                    ptr::from_mut(&mut losses[step]).cast(),
                    worker.buffers.d_loss,
                    size_of::<f32>()
                ));
            }
            sum += losses[step];
        }
        result.average[step] = sum / workers.len() as f32;
        gradient_ring(driver, workers);
        for worker in workers.iter_mut() {
            worker.select(driver);
            worker.adamw();
        }
        for worker in workers.iter() {
            worker.synchronize(driver);
        }
    }
    result
}

struct WeightReport {
    digests: Vec<u32>,
    finite: bool,
    mismatches: usize,
}

fn weight_report(driver: &Driver, workers: &[Worker<'_>]) -> WeightReport {
    let mut report = WeightReport {
        digests: vec![2166136261; workers.len()],
        finite: true,
        mismatches: 0,
    };
    let mut reference = malloc((MODEL * FF) as usize, 0.0f32);
    let mut peer = malloc((MODEL * FF) as usize, 0.0f32);
    for (parameter, count) in COUNTS.into_iter().enumerate() {
        let reference = &mut reference[..count as usize];
        let peer = &mut peer[..count as usize];
        for (index, worker) in workers.iter().enumerate() {
            worker.select(driver);
            let output = if index == 0 {
                &mut *reference
            } else {
                &mut *peer
            };
            unsafe {
                cu!((driver.download)(
                    output.as_mut_ptr().cast(),
                    worker.buffers.d_params[parameter],
                    size_of_val(output)
                ));
            }
            for &value in output.iter() {
                report.finite &= value.is_finite();
                report.digests[index] =
                    (report.digests[index] ^ value.to_bits()).wrapping_mul(16777619);
            }
            if index != 0 {
                report.mismatches += reference
                    .iter()
                    .zip(peer.iter())
                    .filter(|(expected, actual)| expected.to_bits() != actual.to_bits())
                    .count();
            }
        }
    }
    report
}

fn print_losses(losses: &[f32]) {
    for (i, &loss) in losses.iter().enumerate() {
        if i != 0 {
            print!(",");
        }
        print!("{}", Loss(loss));
    }
}

fn report(losses: &Losses, weights: &WeightReport, rc_teardown: Status) -> bool {
    let count = weights.digests.len();
    let finite = losses
        .average
        .iter()
        .chain(losses.per_gpu.iter().flatten())
        .all(|loss| loss.is_finite());
    let decreasing = losses.average.windows(2).all(|pair| pair[1] < pair[0]);
    let synced = weights.mismatches == 0
        && weights
            .digests
            .iter()
            .all(|&digest| digest == weights.digests[0]);
    let passed = weights.finite && finite && decreasing && synced && rc_teardown == 0;
    print!(
        concat!(
            r#"{{"workload":"ddp_ngpu_fp16_fp32_transformer_ffn_training","device_count":{},"#,
            r#""micro_batch":{},"global_batch":{},"d_model":{},"d_ff":{},"num_classes":{},"#,
            r#""steps":{},"p2p_ring_enabled":true,"losses":["#,
        ),
        count,
        BATCH,
        BATCH * count as i32,
        MODEL,
        FF,
        CLASSES,
        STEPS
    );
    print_losses(&losses.average);
    print!(r#"],"per_gpu_losses":["#);
    for (index, row) in losses.per_gpu.iter().enumerate() {
        if index != 0 {
            print!(",");
        }
        print!("[");
        print_losses(row);
        print!("]");
    }
    print!(
        concat!(
            r#"],"loss_step_0":{},"loss_step_7":{},"strictly_decreasing":{},"weights_finite":{},"#,
            r#""per_gpu_weight_digests":["#,
        ),
        Loss(losses.average[0]),
        Loss(losses.average[STEPS - 1]),
        decreasing,
        weights.finite
    );
    for (index, digest) in weights.digests.iter().enumerate() {
        if index != 0 {
            print!(",");
        }
        print!(r#""0x{digest:08x}""#);
    }
    println!(
        r#"],"weight_mismatches":{},"all_weights_synced":{synced},"rc_teardown":{rc_teardown},"passed":{passed}}}"#,
        weights.mismatches
    );
    passed
}

fn main() -> ExitCode {
    let cuda_lib = library(c"libcuda.so.1");
    let blas_lib = library(c"libcublas.so.11");
    let nvrtc_lib = library(c"libnvrtc.so.11.2");
    let random_lib = library(c"libcurand.so.10");
    let driver = symbols(Driver::load(&cuda_lib));
    let launch = symbols(Launch::load(&cuda_lib));
    let blas = symbols(Blas::load(&blas_lib));
    let matmul = symbols(Matmul::load(&blas_lib));
    let compiler = symbols(Compiler::load(&nvrtc_lib));
    let random = symbols(Random::load(&random_lib));
    let mut count = 0;
    unsafe {
        cu!((driver.init)(0));
        cu!((driver.count)(&mut count));
    }
    if count < 2 {
        eprintln!("Need at least 2 GPUs, found {count}");
        return 1.into();
    }
    let mut workers: Vec<_> = (0..count.min(MAX_GPUS as i32))
        .map(|ordinal| Worker::new(&driver, &launch, &matmul, ordinal))
        .collect();
    let Some(ptx) = compile_kernels(
        &compiler,
        TRAINING_SOURCE,
        c"ddp_training_kernels.cu",
        driver.device_attribute,
        workers.iter().map(|worker| worker.device),
    ) else {
        for worker in &workers {
            unsafe { (driver.destroy)(worker.context) };
        }
        return ExitCode::FAILURE;
    };
    if !enable_ring(&driver, &workers) {
        for worker in &workers {
            unsafe { (driver.destroy)(worker.context) };
        }
        return 1.into();
    }

    for (ordinal, worker) in workers.iter_mut().enumerate() {
        setup_worker(&driver, &blas, &ptx, worker);
        initialize(&driver, &random, &worker.buffers, ordinal);
    }
    drop(ptx);
    let losses = train(&driver, &mut workers);
    let weights = weight_report(&driver, &workers);
    let mut teardown = Teardown::default();
    disable_ring(&driver, &workers, &mut teardown);
    for worker in &workers {
        worker.close(&driver, &blas, &mut teardown);
    }
    let passed = report(&losses, &weights, teardown.0);
    ExitCode::from(u8::from(!passed))
}
