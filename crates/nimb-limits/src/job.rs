//! Windows forgets who has started a program. A job remembers it, so that a tool ends together with
//! everything it started. Other systems have groups for that.

use std::process::Child;

#[cfg(windows)]
pub struct Job(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl Job {
    /// What the program starts from now on belongs to the job as well. All of it ends with the job,
    /// also when NimbTray crashes.
    pub fn around(child: &Child) -> Option<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows::Win32::{
            Foundation::HANDLE,
            System::JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            },
        };
        // SAFETY: a job without a name and with the usual rights.
        let job = unsafe { CreateJobObjectW(None, None) }.ok()?;
        // SAFETY: the handle was just made and belongs to nobody else.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(job.0) });
        job.limit(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)?;
        // SAFETY: both handles are open.
        unsafe { AssignProcessToJobObject(job.handle(), HANDLE(child.as_raw_handle())) }.ok()?;
        Some(job)
    }

    /// The tool has ended by itself, so what it has left behind may go on.
    pub fn let_go(self) {
        self.limit(windows::Win32::System::JobObjects::JOB_OBJECT_LIMIT::default());
    }

    pub fn end(self) {}

    fn handle(&self) -> windows::Win32::Foundation::HANDLE {
        use std::os::windows::io::AsRawHandle;
        windows::Win32::Foundation::HANDLE(self.0.as_raw_handle())
    }

    fn limit(&self, flags: windows::Win32::System::JobObjects::JOB_OBJECT_LIMIT) -> Option<()> {
        use windows::Win32::System::JobObjects::{
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = flags;
        // SAFETY: the job is open, and the pointer and the size belong to the same structure.
        unsafe {
            SetInformationJobObject(
                self.handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        }
        .ok()
    }
}

#[cfg(not(windows))]
pub struct Job;

#[cfg(not(windows))]
impl Job {
    pub fn around(_child: &Child) -> Option<Self> {
        None
    }

    pub fn let_go(self) {}

    pub fn end(self) {}
}
