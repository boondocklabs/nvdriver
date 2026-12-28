// SPDX-License-Identifier: MIT
//! FP16/FP32 transformer feed-forward training with cuBLAS, NVRTC, cuRAND, and CUDA Graph replay.
//! Build: rustc --edition=2024 -O tools/cuda_ml_training_parity.rs -o target/hardware-hello/cuda-ml-training-parity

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

type Graph = *mut c_void;
type GraphExec = *mut c_void;
const BATCH: i32 = 64;
const MODEL: i32 = 256;
const FF: i32 = 512;
const CLASSES: i32 = 32;
const STEPS: usize = 10;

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

extern "C" __global__ void cast_f16_to_f32(const unsigned short *in, float *out, int n) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) out[i] = f16_to_f32_bits(in[i]);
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
        device: fn(*mut Device, i32) = c"cuDeviceGet";
        device_attribute: fn(*mut i32, i32, Device) = c"cuDeviceGetAttribute";
        create: fn(*mut Context, u32, Device) = c"cuCtxCreate_v2";
        destroy: fn(Context) = c"cuCtxDestroy_v2";
        synchronize: fn() = c"cuCtxSynchronize";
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
        begin_capture: fn(Stream, i32) = c"cuStreamBeginCapture_v2";
        end_capture: fn(Stream, *mut Graph) = c"cuStreamEndCapture";
        graph_instantiate: fn(*mut GraphExec, Graph, u64) = c"cuGraphInstantiateWithFlags";
        graph_launch: fn(GraphExec, Stream) = c"cuGraphLaunch";
        graph_exec_destroy: fn(GraphExec) = c"cuGraphExecDestroy";
        graph_destroy: fn(Graph) = c"cuGraphDestroy";
    }
}

#[derive(Default)]
struct Buffers {
    d_x: DevicePtr,
    d_targets: DevicePtr,
    d_step: DevicePtr,
    d_sample_loss: DevicePtr,
    d_loss: DevicePtr,
    d_gamma1: DevicePtr,
    d_beta1: DevicePtr,
    d_w1: DevicePtr,
    d_b1: DevicePtr,
    d_w2: DevicePtr,
    d_b2: DevicePtr,
    d_gamma2: DevicePtr,
    d_beta2: DevicePtr,
    d_w3: DevicePtr,
    d_b3: DevicePtr,
    d_dgamma1: DevicePtr,
    d_dbeta1: DevicePtr,
    d_dw1: DevicePtr,
    d_db1: DevicePtr,
    d_dw2: DevicePtr,
    d_db2: DevicePtr,
    d_dgamma2: DevicePtr,
    d_dbeta2: DevicePtr,
    d_dw3: DevicePtr,
    d_db3: DevicePtr,
    d_m: [DevicePtr; 10],
    d_v: [DevicePtr; 10],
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
    fn_cast_f16_f32: Function,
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
    fn_adamw: Function,
    fn_inc_step: Function,
}

const WEIGHTS: [i32; 10] = [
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
struct Train<'a> {
    compute: Compute<'a>,
    kernels: Kernels,
    buffers: Buffers,
}

impl Train<'_> {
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

    fn adamw(
        &self,
        mut weight: DevicePtr,
        mut grad: DevicePtr,
        mut m: DevicePtr,
        mut v: DevicePtr,
        mut count: i32,
        mut decay: f32,
    ) {
        let (mut lr, mut beta1, mut beta2, mut eps) = (3e-3_f32, 0.9_f32, 0.999_f32, 1e-8_f32);
        let mut step = self.buffers.d_step;
        self.compute.launch_1d(
            self.kernels.fn_adamw,
            count,
            &mut [
                argument(&mut weight),
                argument(&mut grad),
                argument(&mut m),
                argument(&mut v),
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
}

fn enqueue_training_step(s: &mut Train) {
    let (mut b, mut d, mut f, mut c) = (BATCH, MODEL, FF, CLASSES);
    let mut ln_eps = 1e-5f32;

    /* 1. LayerNorm 1 forward */
    {
        let mut args = [
            argument(&mut s.buffers.d_x),
            argument(&mut s.buffers.d_gamma1),
            argument(&mut s.buffers.d_beta1),
            argument(&mut s.buffers.d_x_ln1),
            argument(&mut s.buffers.d_mean1),
            argument(&mut s.buffers.d_rstd1),
            argument(&mut b),
            argument(&mut d),
            argument(&mut ln_eps),
        ];
        s.compute
            .launch(s.kernels.fn_ln_fwd, b as u32, 256, &mut args);
    }

    /* 2. Cast X_ln1 & W1 to FP16, then Tensor Core GEMM: H1_raw[b, f] = X_ln1_h @ W1_h */
    s.cast(s.buffers.d_x_ln1, s.buffers.d_x_ln1_h, b * d);
    s.cast(s.buffers.d_w1, s.buffers.d_w1_h, d * f);
    s.compute.gemm_forward(
        s.buffers.d_x_ln1_h,
        s.buffers.d_w1_h,
        s.buffers.d_h1_raw,
        b,
        f,
        d,
    );

    /* 3. Add bias1 + GELU forward */
    {
        let mut args = [
            argument(&mut s.buffers.d_h1_raw),
            argument(&mut s.buffers.d_b1),
            argument(&mut s.buffers.d_h1_pre),
            argument(&mut s.buffers.d_h1),
            argument(&mut b),
            argument(&mut f),
        ];
        s.compute
            .launch_1d(s.kernels.fn_bias_gelu_fwd, b * f, &mut args);
    }

    /* 4. Cast H1 & W2 to FP16, then Tensor Core GEMM: H2_raw[b, d] = H1_h @ W2_h */
    s.cast(s.buffers.d_h1, s.buffers.d_h1_h, b * f);
    s.cast(s.buffers.d_w2, s.buffers.d_w2_h, f * d);
    s.compute.gemm_forward(
        s.buffers.d_h1_h,
        s.buffers.d_w2_h,
        s.buffers.d_h2_raw,
        b,
        d,
        f,
    );

    /* 5. Residual + bias2: Res = X + H2_raw + b2 */
    {
        let mut args = [
            argument(&mut s.buffers.d_x),
            argument(&mut s.buffers.d_h2_raw),
            argument(&mut s.buffers.d_b2),
            argument(&mut s.buffers.d_res),
            argument(&mut b),
            argument(&mut d),
        ];
        s.compute.launch_1d(s.kernels.fn_res_bias, b * d, &mut args);
    }

    /* 6. LayerNorm 2 forward */
    {
        let mut args = [
            argument(&mut s.buffers.d_res),
            argument(&mut s.buffers.d_gamma2),
            argument(&mut s.buffers.d_beta2),
            argument(&mut s.buffers.d_x_ln2),
            argument(&mut s.buffers.d_mean2),
            argument(&mut s.buffers.d_rstd2),
            argument(&mut b),
            argument(&mut d),
            argument(&mut ln_eps),
        ];
        s.compute
            .launch(s.kernels.fn_ln_fwd, b as u32, 256, &mut args);
    }

    /* 7. Cast X_ln2 & W3 to FP16, then Tensor Core GEMM: Logits[b, c] = X_ln2_h @ W3_h + b3 */
    s.cast(s.buffers.d_x_ln2, s.buffers.d_x_ln2_h, b * d);
    s.cast(s.buffers.d_w3, s.buffers.d_w3_h, d * c);
    s.compute.gemm_forward(
        s.buffers.d_x_ln2_h,
        s.buffers.d_w3_h,
        s.buffers.d_logits,
        b,
        c,
        d,
    );
    {
        let mut args = [
            argument(&mut s.buffers.d_logits),
            argument(&mut s.buffers.d_b3),
            argument(&mut b),
            argument(&mut c),
        ];
        s.compute.launch_1d(s.kernels.fn_add_bias, b * c, &mut args);
    }

    /* 8. Softmax + Cross-Entropy loss & dLogits */
    {
        let mut args = [
            argument(&mut s.buffers.d_logits),
            argument(&mut s.buffers.d_targets),
            argument(&mut s.buffers.d_dlogits),
            argument(&mut s.buffers.d_sample_loss),
            argument(&mut b),
            argument(&mut c),
        ];
        s.compute
            .launch(s.kernels.fn_softmax_ce, b as u32, c as u32, &mut args);
    }
    {
        let mut args = [
            argument(&mut s.buffers.d_sample_loss),
            argument(&mut s.buffers.d_loss),
            argument(&mut b),
        ];
        s.compute.launch(s.kernels.fn_mean_loss, 1, 1, &mut args);
    }

    /* 9. Backward through Classifier Head */
    {
        let mut args = [
            argument(&mut s.buffers.d_dlogits),
            argument(&mut s.buffers.d_db3),
            argument(&mut b),
            argument(&mut c),
        ];
        s.compute.launch_1d(s.kernels.fn_reduce_bias, c, &mut args);
    }
    s.cast(s.buffers.d_dlogits, s.buffers.d_dlogits_h, b * c);
    s.compute.gemm_weight_gradient(
        s.buffers.d_x_ln2_h,
        s.buffers.d_dlogits_h,
        s.buffers.d_dw3,
        b,
        c,
        d,
    );
    s.compute.gemm_activation_gradient(
        s.buffers.d_dlogits_h,
        s.buffers.d_w3_h,
        s.buffers.d_dx_ln2,
        b,
        c,
        d,
    );

    /* 10. Backward through LayerNorm 2 */
    {
        let mut args = [
            argument(&mut s.buffers.d_dx_ln2),
            argument(&mut s.buffers.d_res),
            argument(&mut s.buffers.d_mean2),
            argument(&mut s.buffers.d_rstd2),
            argument(&mut s.buffers.d_gamma2),
            argument(&mut s.buffers.d_dres),
            argument(&mut b),
            argument(&mut d),
        ];
        s.compute
            .launch(s.kernels.fn_ln_bwd_dx, b as u32, 256, &mut args);
    }
    {
        let mut args = [
            argument(&mut s.buffers.d_dx_ln2),
            argument(&mut s.buffers.d_res),
            argument(&mut s.buffers.d_mean2),
            argument(&mut s.buffers.d_rstd2),
            argument(&mut s.buffers.d_dgamma2),
            argument(&mut s.buffers.d_dbeta2),
            argument(&mut b),
            argument(&mut d),
        ];
        s.compute.launch_1d(s.kernels.fn_ln_bwd_dg, d, &mut args);
    }

    /* 11. Backward through FFN Layer 2 */
    {
        let mut args = [
            argument(&mut s.buffers.d_dres),
            argument(&mut s.buffers.d_db2),
            argument(&mut b),
            argument(&mut d),
        ];
        s.compute.launch_1d(s.kernels.fn_reduce_bias, d, &mut args);
    }
    s.cast(s.buffers.d_dres, s.buffers.d_dres_h, b * d);
    s.compute.gemm_weight_gradient(
        s.buffers.d_h1_h,
        s.buffers.d_dres_h,
        s.buffers.d_dw2,
        b,
        d,
        f,
    );
    s.compute.gemm_activation_gradient(
        s.buffers.d_dres_h,
        s.buffers.d_w2_h,
        s.buffers.d_dh1,
        b,
        d,
        f,
    );

    /* 12. Backward through GELU + FFN Layer 1 */
    {
        let mut n = b * f;
        let mut args = [
            argument(&mut s.buffers.d_dh1),
            argument(&mut s.buffers.d_h1_pre),
            argument(&mut s.buffers.d_dh1_pre),
            argument(&mut n),
        ];
        s.compute.launch_1d(s.kernels.fn_gelu_bwd, n, &mut args);
    }
    {
        let mut args = [
            argument(&mut s.buffers.d_dh1_pre),
            argument(&mut s.buffers.d_db1),
            argument(&mut b),
            argument(&mut f),
        ];
        s.compute.launch_1d(s.kernels.fn_reduce_bias, f, &mut args);
    }
    s.cast(s.buffers.d_dh1_pre, s.buffers.d_dh1_pre_h, b * f);
    s.compute.gemm_weight_gradient(
        s.buffers.d_x_ln1_h,
        s.buffers.d_dh1_pre_h,
        s.buffers.d_dw1,
        b,
        f,
        d,
    );
    s.compute.gemm_activation_gradient(
        s.buffers.d_dh1_pre_h,
        s.buffers.d_w1_h,
        s.buffers.d_dx_ln1,
        b,
        f,
        d,
    );

    /* 13. Backward through LayerNorm 1 */
    {
        let mut args = [
            argument(&mut s.buffers.d_dx_ln1),
            argument(&mut s.buffers.d_x),
            argument(&mut s.buffers.d_mean1),
            argument(&mut s.buffers.d_rstd1),
            argument(&mut s.buffers.d_gamma1),
            argument(&mut s.buffers.d_dx),
            argument(&mut b),
            argument(&mut d),
        ];
        s.compute
            .launch(s.kernels.fn_ln_bwd_dx, b as u32, 256, &mut args);
    }
    {
        let mut args = [
            argument(&mut s.buffers.d_dx_ln1),
            argument(&mut s.buffers.d_x),
            argument(&mut s.buffers.d_mean1),
            argument(&mut s.buffers.d_rstd1),
            argument(&mut s.buffers.d_dgamma1),
            argument(&mut s.buffers.d_dbeta1),
            argument(&mut b),
            argument(&mut d),
        ];
        s.compute.launch_1d(s.kernels.fn_ln_bwd_dg, d, &mut args);
    }

    /* 14. AdamW optimizer step on all 10 parameter tensors */
    s.adamw(
        s.buffers.d_w1,
        s.buffers.d_dw1,
        s.buffers.d_m[0],
        s.buffers.d_v[0],
        d * f,
        1e-2f32,
    );
    s.adamw(
        s.buffers.d_b1,
        s.buffers.d_db1,
        s.buffers.d_m[1],
        s.buffers.d_v[1],
        f,
        0.0f32,
    );
    s.adamw(
        s.buffers.d_w2,
        s.buffers.d_dw2,
        s.buffers.d_m[2],
        s.buffers.d_v[2],
        f * d,
        1e-2f32,
    );
    s.adamw(
        s.buffers.d_b2,
        s.buffers.d_db2,
        s.buffers.d_m[3],
        s.buffers.d_v[3],
        d,
        0.0f32,
    );
    s.adamw(
        s.buffers.d_w3,
        s.buffers.d_dw3,
        s.buffers.d_m[4],
        s.buffers.d_v[4],
        d * c,
        1e-2f32,
    );
    s.adamw(
        s.buffers.d_b3,
        s.buffers.d_db3,
        s.buffers.d_m[5],
        s.buffers.d_v[5],
        c,
        0.0f32,
    );
    s.adamw(
        s.buffers.d_gamma1,
        s.buffers.d_dgamma1,
        s.buffers.d_m[6],
        s.buffers.d_v[6],
        d,
        0.0f32,
    );
    s.adamw(
        s.buffers.d_beta1,
        s.buffers.d_dbeta1,
        s.buffers.d_m[7],
        s.buffers.d_v[7],
        d,
        0.0f32,
    );
    s.adamw(
        s.buffers.d_gamma2,
        s.buffers.d_dgamma2,
        s.buffers.d_m[8],
        s.buffers.d_v[8],
        d,
        0.0f32,
    );
    s.adamw(
        s.buffers.d_beta2,
        s.buffers.d_dbeta2,
        s.buffers.d_m[9],
        s.buffers.d_v[9],
        d,
        0.0f32,
    );

    /* 15. Increment device step counter for next AdamW bias correction */
    {
        let mut args = [argument(&mut s.buffers.d_step)];
        s.compute.launch(s.kernels.fn_inc_step, 1, 1, &mut args);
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
            (&mut data.d_w1, d * f * size_of::<f32>()),
            (&mut data.d_b1, f * size_of::<f32>()),
            (&mut data.d_w2, f * d * size_of::<f32>()),
            (&mut data.d_b2, d * size_of::<f32>()),
            (&mut data.d_w3, d * c * size_of::<f32>()),
            (&mut data.d_b3, c * size_of::<f32>()),
            (&mut data.d_gamma1, d * size_of::<f32>()),
            (&mut data.d_beta1, d * size_of::<f32>()),
            (&mut data.d_gamma2, d * size_of::<f32>()),
            (&mut data.d_beta2, d * size_of::<f32>()),
            (&mut data.d_dw1, d * f * size_of::<f32>()),
            (&mut data.d_db1, f * size_of::<f32>()),
            (&mut data.d_dw2, f * d * size_of::<f32>()),
            (&mut data.d_db2, d * size_of::<f32>()),
            (&mut data.d_dw3, d * c * size_of::<f32>()),
            (&mut data.d_db3, c * size_of::<f32>()),
            (&mut data.d_dgamma1, d * size_of::<f32>()),
            (&mut data.d_dbeta1, d * size_of::<f32>()),
            (&mut data.d_dgamma2, d * size_of::<f32>()),
            (&mut data.d_dbeta2, d * size_of::<f32>()),
        ] {
            cu!((driver.alloc)(output, bytes));
        }

        for (index, count) in WEIGHTS.into_iter().enumerate() {
            let count = count as usize;
            cu!((driver.alloc)(
                &mut data.d_m[index],
                count * size_of::<f32>()
            ));
            cu!((driver.alloc)(
                &mut data.d_v[index],
                count * size_of::<f32>()
            ));
            cu!((driver.memset)(data.d_m[index], 0, count));
            cu!((driver.memset)(data.d_v[index], 0, count));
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
        for address in [
            data.d_x,
            data.d_targets,
            data.d_step,
            data.d_sample_loss,
            data.d_loss,
            data.d_w1,
            data.d_b1,
            data.d_w2,
            data.d_b2,
            data.d_w3,
            data.d_b3,
            data.d_gamma1,
            data.d_beta1,
            data.d_gamma2,
            data.d_beta2,
            data.d_dw1,
            data.d_db1,
            data.d_dw2,
            data.d_db2,
            data.d_dw3,
            data.d_db3,
            data.d_dgamma1,
            data.d_dbeta1,
            data.d_dgamma2,
            data.d_dbeta2,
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
        for (&m, &v) in data.d_m.iter().zip(&data.d_v) {
            teardown.record((driver.free)(m), "cuMemFree");
            teardown.record((driver.free)(v), "cuMemFree");
        }
    }
}

fn load_kernels(driver: &Driver, module: Module, kernels: &mut Kernels) {
    unsafe {
        for (output, name) in [
            (&mut kernels.fn_cast_f32_f16, c"cast_f32_to_f16"),
            (&mut kernels.fn_cast_f16_f32, c"cast_f16_to_f32"),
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
            (&mut kernels.fn_adamw, c"adamw_step"),
            (&mut kernels.fn_inc_step, c"inc_step_kernel"),
        ] {
            cu!((driver.function)(output, module, name.as_ptr()));
        }
    }
}

fn initialize(driver: &Driver, random: &Random, data: &Buffers) {
    let (b, d, f, c) = (
        BATCH as usize,
        MODEL as usize,
        FF as usize,
        CLASSES as usize,
    );
    let mut generator = ptr::null_mut();
    unsafe {
        lib!((random.create)(&mut generator, 161));
        lib!((random.seed)(generator, 20261126));
        for (address, count, deviation) in [
            (data.d_w1, d * f, 0.0625),
            (data.d_w2, f * d, 0.0442),
            (data.d_w3, d * c, 0.0625),
            (data.d_x, b * d, 1.0),
        ] {
            lib!((random.normal)(
                generator,
                device_mut(address),
                count,
                0.0,
                deviation
            ));
        }
        lib!((random.destroy)(generator));

        for (address, count) in [
            (data.d_b1, f),
            (data.d_b2, d),
            (data.d_b3, c),
            (data.d_beta1, d),
            (data.d_beta2, d),
        ] {
            cu!((driver.memset)(address, 0, count));
        }

        let ones = [1.0f32; MODEL as usize];
        for address in [data.d_gamma1, data.d_gamma2] {
            cu!((driver.upload)(
                address,
                ones.as_ptr().cast(),
                size_of_val(&ones)
            ));
        }
        let targets: [i32; BATCH as usize] = std::array::from_fn(|i| i as i32 % CLASSES);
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

fn train(driver: &Driver, state: &mut Train, teardown: &mut Teardown) -> [f32; STEPS] {
    let data = &mut state.buffers;
    let (gamma, half, single) = (data.d_gamma1, data.d_x_ln1_h, data.d_x_ln1);
    state.cast(gamma, half, MODEL);
    let (mut half, mut single, mut count) = (half, single, MODEL);
    state.compute.launch_1d(
        state.kernels.fn_cast_f16_f32,
        count,
        &mut [
            argument(&mut half),
            argument(&mut single),
            argument(&mut count),
        ],
    );
    unsafe { cu!((driver.synchronize)()) };

    let mut losses = [0.0; STEPS];
    enqueue_training_step(state);
    unsafe {
        cu!((driver.stream_sync)(state.compute.stream));
        cu!((driver.download)(
            ptr::from_mut(&mut losses[0]).cast(),
            state.buffers.d_loss,
            size_of::<f32>()
        ));
    }

    let mut graph = ptr::null_mut();
    let mut exec = ptr::null_mut();
    unsafe { cu!((driver.begin_capture)(state.compute.stream, 0)) };
    enqueue_training_step(state);
    unsafe {
        cu!((driver.end_capture)(state.compute.stream, &mut graph));
        cu!((driver.graph_instantiate)(&mut exec, graph, 0));
        for loss in &mut losses[1..] {
            cu!((driver.graph_launch)(exec, state.compute.stream));
            cu!((driver.stream_sync)(state.compute.stream));
            cu!((driver.download)(
                ptr::from_mut(loss).cast(),
                state.buffers.d_loss,
                size_of::<f32>()
            ));
        }
        teardown.record((driver.graph_exec_destroy)(exec), "cuGraphExecDestroy");
        teardown.record((driver.graph_destroy)(graph), "cuGraphDestroy");
    }
    losses
}

fn weight_digest(driver: &Driver, data: &Buffers) -> (u32, bool) {
    let mut digest = 2166136261u32;
    let mut finite = true;
    let mut weights = malloc((MODEL * FF) as usize, 0.0f32);
    let addresses = [
        data.d_w1,
        data.d_b1,
        data.d_w2,
        data.d_b2,
        data.d_w3,
        data.d_b3,
        data.d_gamma1,
        data.d_beta1,
        data.d_gamma2,
        data.d_beta2,
    ];
    for (address, count) in addresses.into_iter().zip(WEIGHTS) {
        let buffer = &mut weights[..count as usize];
        unsafe {
            cu!((driver.download)(
                buffer.as_mut_ptr().cast(),
                address,
                size_of_val(buffer)
            ))
        };
        for weight in buffer {
            finite &= weight.is_finite();
            digest = (digest ^ weight.to_bits()).wrapping_mul(16777619);
        }
    }
    (digest, finite)
}

fn print_report(losses: [f32; STEPS], digest: u32, finite: bool, rc_teardown: Status) -> bool {
    let first = losses[0];
    let last = losses[STEPS - 1];
    let strictly_decreasing = losses.windows(2).all(|w| w[1] < w[0]);
    let passed = finite
        && losses.iter().all(|loss| loss.is_finite())
        && last < first
        && strictly_decreasing
        && rc_teardown == 0;

    print!(
        concat!(
            r#"{{"workload":"fp16_fp32_transformer_ffn_training","batch":{},"d_model":{},"d_ff":{},"#,
            r#""num_classes":{},"steps":{},"graph_replays":{},"losses":["#,
        ),
        BATCH,
        MODEL,
        FF,
        CLASSES,
        STEPS,
        STEPS - 1
    );
    for (i, loss) in losses.into_iter().enumerate() {
        if i != 0 {
            print!(",");
        }
        print!("{}", Loss(loss));
    }
    println!(
        concat!(
            r#"],"loss_step_0":{},"loss_step_9":{},"strictly_decreasing":{},"#,
            r#""weights_finite":{},"weight_digest":"0x{:08x}","rc_teardown":{},"passed":{}}}"#,
        ),
        Loss(first),
        Loss(last),
        strictly_decreasing,
        finite,
        digest,
        rc_teardown,
        passed
    );
    passed
}

fn main() -> ExitCode {
    let cuda_lib = library(c"libcuda.so.1");
    let blas_lib = library(c"libcublas.so.11");
    let nvrtc_lib = library(c"libnvrtc.so.11.2");
    let random_lib = library(c"libcurand.so.10");
    let driver = symbols(Driver::load(&cuda_lib));
    let blas = symbols(Blas::load(&blas_lib));
    let compiler = symbols(Compiler::load(&nvrtc_lib));
    let random = symbols(Random::load(&random_lib));

    let mut device = 0;
    let mut context = ptr::null_mut();
    unsafe {
        cu!((driver.init)(0));
        cu!((driver.device)(&mut device, 0));
        cu!((driver.create)(&mut context, 0, device));
    }
    let launch = symbols(Launch::load(&cuda_lib));
    let matmul = symbols(Matmul::load(&blas_lib));
    let mut state = Train {
        compute: Compute {
            launch: &launch,
            blas: &matmul,
            stream: ptr::null_mut(),
            handle: ptr::null_mut(),
        },
        kernels: Kernels::default(),
        buffers: Buffers::default(),
    };
    let Some(ptx) = compile_kernels(
        &compiler,
        TRAINING_SOURCE,
        c"ml_training_kernels.cu",
        driver.device_attribute,
        [device],
    ) else {
        unsafe { (driver.destroy)(context) };
        return ExitCode::FAILURE;
    };
    let mut module = ptr::null_mut();
    unsafe { cu!((driver.module)(&mut module, ptx.as_ptr().cast())) };
    drop(ptx);
    load_kernels(&driver, module, &mut state.kernels);
    unsafe {
        cu!((driver.stream_create)(&mut state.compute.stream, 1));
        lib!((blas.create)(&mut state.compute.handle));
        lib!((blas.set_stream)(
            state.compute.handle,
            state.compute.stream
        ));
    }

    allocate(&driver, &mut state.buffers);
    initialize(&driver, &random, &state.buffers);
    let mut teardown = Teardown::default();
    let losses = train(&driver, &mut state, &mut teardown);
    let (digest, finite) = weight_digest(&driver, &state.buffers);
    unsafe {
        teardown.record((blas.destroy)(state.compute.handle), "cublasDestroy");
        teardown.record(
            (driver.stream_destroy)(state.compute.stream),
            "cuStreamDestroy",
        );
        teardown.record((driver.unload)(module), "cuModuleUnload");
    }
    free_buffers(&driver, &state.buffers, &mut teardown);
    unsafe { teardown.record((driver.destroy)(context), "cuCtxDestroy") };
    let passed = print_report(losses, digest, finite, teardown.0);
    ExitCode::from(u8::from(!passed))
}
