//! Ties a process and everything it starts to our lifetime.

use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::Child,
};

use windows::Win32::{
    Foundation::HANDLE,
    System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    },
};

/// Dropping the job kills its processes. Windows closes the handle even when we
/// crash, so no ssh process is ever left behind. With jump hosts there are
/// several: ssh starts another ssh for each one.
pub struct Job(OwnedHandle);

impl Job {
    pub fn containing(child: &Child) -> windows::core::Result<Self> {
        // SAFETY: plain FFI calls. The handle is fresh, so `OwnedHandle` is its
        // only owner, and `limits` outlives the call that reads it.
        unsafe {
            let raw = CreateJobObjectW(None, None)?;
            let job = Self(OwnedHandle::from_raw_handle(raw.0));

            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )?;
            AssignProcessToJobObject(job.handle(), HANDLE(child.as_raw_handle()))?;
            Ok(job)
        }
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}
