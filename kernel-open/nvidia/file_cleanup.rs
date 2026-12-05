// SPDX-License-Identifier: MIT

//! Ownership transfer for a file whose final close can require deferred retries.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Attempt {
    Release,
    Retry,
}

pub(super) trait Cleanup {
    type File;

    fn close(&self, file: &mut Self::File) -> i32;
    fn destroy(&self, file: Self::File);
    fn pin(&self);
    fn unpin(&self);
    fn requeue(&self, file: Self::File, attempt: Attempt, error: i32);
}

/// Release starts with the VFS reference. A retry starts with the retained
/// worker pin and either transfers it back to the queue or releases it last.
pub(super) fn close<B: Cleanup>(backend: &B, mut file: B::File, attempt: Attempt) -> i32 {
    let result = backend.close(&mut file);
    if result == 0 {
        backend.destroy(file);
        if attempt == Attempt::Retry {
            backend.unpin();
        }
    } else {
        if attempt == Attempt::Release {
            backend.pin();
        }
        backend.requeue(file, attempt, result);
    }
    result
}
