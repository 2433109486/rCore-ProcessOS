#![no_std]
#![no_main]

#[macro_use]
extern crate user_lib;

use user_lib::{ProcInfo, get_time, getpid, list_procs};

const MAX_PROCS: usize = 16;

fn state_name(state: i32) -> &'static str {
    match state {
        0 => "READY",
        1 => "RUNNING",
        2 => "ZOMBIE",
        _ => "UNKNOWN",
    }
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    let zero = ProcInfo {
        pid: 0,
        parent: 0,
        state: 0,
        pages: 0,
        dynamic_pages: 0,
        exit_code: 0,
    };
    let mut processes = [zero; MAX_PROCS];
    let count = list_procs(&mut processes);
    println!("sysinfo: pid={}, uptime={} ms", getpid(), get_time());
    if count < 0 {
        println!("sysinfo: list_procs failed");
        return 1;
    }
    println!(" PID  PPID  STATE    PAGES  MMAP  EXIT");
    for process in processes.iter().take(count as usize) {
        println!(
            "{:4}  {:4}  {:7}  {:5}  {:4}  {:4}",
            process.pid,
            process.parent,
            state_name(process.state),
            process.pages,
            process.dynamic_pages,
            process.exit_code
        );
    }
    0
}
