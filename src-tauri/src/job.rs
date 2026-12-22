//! A Windows job object that ties every process the app spawns to the app's
//! own lifetime. The job is created once, on first use, and its handle is
//! intentionally never closed: when the app process dies — however abruptly,
//! including a hard kill — the handle closes and the OS terminates every
//! process in the job (basalt.exe and anything it spawns). Without this, a
//! killed station would leave the inference server running.

use std::ffi::c_void;
use std::io;
use std::sync::OnceLock;

const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
const JOBOBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;

// Field order and types must match winnt.h from the Windows SDK.
#[repr(C)]
#[derive(Default)]
struct BasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
#[derive(Default)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
#[derive(Default)]
struct ExtendedLimitInformation {
    basic_limit_information: BasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(job_attributes: *const c_void, name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(
        job: *mut c_void,
        job_object_information_class: i32,
        job_object_information: *const c_void,
        job_object_information_length: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
}

/// The app-wide job handle as an isize (raw pointers are not Sync); 0 means
/// creation failed. A static so every thread that spawns a process can assign
/// to it; never closed until the process exits.
static JOB: OnceLock<isize> = OnceLock::new();

fn create_job() -> isize {
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return 0;
        }
        let mut info = ExtendedLimitInformation::default();
        info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
            &info as *const ExtendedLimitInformation as *const c_void,
            std::mem::size_of::<ExtendedLimitInformation>() as u32,
        );
        if ok == 0 {
            0
        } else {
            job as isize
        }
    }
}

/// Attach a freshly spawned process to the app job so it dies with the app.
///
/// # Safety
///
/// `process` must be a valid process handle with PROCESS_SET_QUOTA and
/// PROCESS_TERMINATE access.
pub unsafe fn assign(process: *mut c_void) -> io::Result<()> {
    let job = *JOB.get_or_init(create_job) as *mut c_void;
    if job.is_null() {
        return Err(io::Error::other("job object unavailable"));
    }
    if AssignProcessToJobObject(job, process) == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
