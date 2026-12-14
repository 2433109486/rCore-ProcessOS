#![no_std]
#![no_main]
#![allow(clippy::println_empty_string)]

extern crate alloc;

#[macro_use]
extern crate user_lib;

const LF: u8 = 0x0au8;
const CR: u8 = 0x0du8;
const DL: u8 = 0x7fu8;
const BS: u8 = 0x08u8;

use alloc::string::String;
use alloc::vec::Vec;
use user_lib::console::getchar;
use user_lib::dymanic::{PROT_READ, PROT_WRITE, VmRegion};
use user_lib::{ProcInfo, exec, fork, list_procs, waitpid};

const MAX_LINE: usize = 160;
const HISTORY_LIMIT: usize = 16;

fn print_help() {
    println!("Built-in commands:");
    println!("  help                 show this help");
    println!("  apps                 list available user programs");
    println!("  ps                   show scheduler and address-space state");
    println!("  history              show recent commands");
    println!("  echo <text>          print text");
    println!("  clear                clear the terminal");
    println!("  map [pages]          mmap writable anonymous pages in this shell");
    println!("  mappings             list mappings owned by this shell");
    println!("  unmap <addr|index>   munmap a shell-owned mapping");
    println!("  calc                 run the integer calculator");
    println!("  mmap-test            dynamic mmap/munmap and fork-isolation test");
    println!("  sysinfo              process and virtual-memory overview");
    println!("  run <program>        run a user program by name");
    println!("Any other command is treated as a user program name.");
}

fn print_apps() {
    println!("User applications bundled in this kernel:");
    println!("  calculator  mmap_test  sysinfo  hello_world  forktest");
    println!("  forktest_simple  forktest2  forktree  matrix  sleep");
    println!("  sleep_simple  yield  exit  fantastic_text  stack_overflow");
    println!("  initproc  user_shell  usertests  usertests-simple  forkexec");
}

fn state_name(state: i32) -> &'static str {
    match state {
        0 => "READY",
        1 => "RUNNING",
        2 => "ZOMBIE",
        _ => "UNKNOWN",
    }
}

fn print_processes() {
    let zero = ProcInfo {
        pid: 0,
        parent: 0,
        state: 0,
        pages: 0,
        dynamic_pages: 0,
        exit_code: 0,
    };
    let mut processes = [zero; 32];
    let count = list_procs(&mut processes);
    if count < 0 {
        println!("ps: syscall failed");
        return;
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
}

fn parse_usize(text: &str) -> Option<usize> {
    let text = text.trim();
    let (digits, radix) = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(digits) => (digits, 16),
        None => (text, 10),
    };
    if digits.is_empty() {
        return None;
    }
    usize::from_str_radix(digits, radix).ok()
}

fn map_memory(args: &str, regions: &mut Vec<VmRegion>) {
    let pages = if args.is_empty() {
        1
    } else {
        match parse_usize(args) {
            Some(pages) => pages,
            None => {
                println!("usage: map [pages]");
                return;
            }
        }
    };
    if pages == 0 || pages > 256 {
        println!("map: pages must be in 1..=256");
        return;
    }
    match VmRegion::new(pages * 4096, PROT_READ | PROT_WRITE) {
        Some(region) => {
            println!(
                "mapped 0x{:x}, {} page(s), index {}",
                region.start(),
                pages,
                regions.len() + 1
            );
            regions.push(region);
        }
        None => {
            println!("map: allocation failed");
        }
    }
}

fn unmap_memory(args: &str, regions: &mut Vec<VmRegion>) {
    let token = match parse_usize(args) {
        Some(token) => token,
        None => {
            println!("usage: unmap <mapping-address|index>");
            return;
        }
    };
    if let Some(index) = regions.iter().position(|region| region.start() == token) {
        let region = regions.remove(index);
        println!(
            "unmapped 0x{:x}, {} page(s)",
            region.start(),
            region.len() / 4096
        );
        return;
    }
    if token > 0 && token <= regions.len() {
        let region = regions.remove(token - 1);
        println!(
            "unmapped 0x{:x}, {} page(s)",
            region.start(),
            region.len() / 4096
        );
    } else {
        println!("unmap: mapping not found");
    }
}

fn print_mappings(regions: &[VmRegion]) {
    if regions.is_empty() {
        println!("no dynamic mappings");
        return;
    }
    println!(" IDX  START       PAGES  PROT");
    for (index, region) in regions.iter().enumerate() {
        println!(
            "{:4}  0x{:08x}  {:5}  {}",
            index + 1,
            region.start(),
            region.len() / 4096,
            if region.prot() & PROT_WRITE != 0 {
                "RW"
            } else {
                "R"
            }
        );
    }
}

fn run_application(name: &str) {
    let mut path = String::from(name);
    path.push('\0');
    let pid = fork();
    if pid == 0 {
        if exec(path.as_str()) == -1 {
            println!("shell: program '{}' not found", name);
            user_lib::exit(127);
        }
        unreachable!();
    } else if pid > 0 {
        let mut exit_code = 0;
        let exit_pid = waitpid(pid as usize, &mut exit_code);
        if exit_pid == pid {
            println!("Shell: Process {} exited with code {}", pid, exit_code);
        } else {
            println!("Shell: waitpid failed, pid={}", pid);
        }
    } else {
        println!("Shell: fork failed");
    }
}

fn command_and_args(line: &str) -> (&str, &str) {
    let trimmed = line.trim();
    match trimmed.find(char::is_whitespace) {
        Some(index) => (&trimmed[..index], trimmed[index..].trim()),
        None => (trimmed, ""),
    }
}

fn execute_line(line: &str, regions: &mut Vec<VmRegion>) {
    let (command, args) = command_and_args(line);
    if command.is_empty() {
        return;
    }
    match command {
        "help" | "?" => print_help(),
        "apps" | "ls" => print_apps(),
        "ps" => print_processes(),
        "echo" => {
            println!("{}", args);
        }
        "clear" => {
            print!("\x1b[2J\x1b[H");
        }
        "map" => map_memory(args, regions),
        "mappings" => print_mappings(regions),
        "unmap" | "munmap" => unmap_memory(args, regions),
        "history" => {
            // History is printed by the caller, which owns the buffer.
            println!("history: internal dispatch error");
        }
        "version" | "about" => {
            println!("rCore ProcessOS extension: user shell + dynamic mmap + calculator");
        }
        "calc" => run_application("calculator"),
        "mmap-test" | "mmaptest" => run_application("mmap_test"),
        "sysinfo" => run_application("sysinfo"),
        "run" => {
            let (program, _) = command_and_args(args);
            if program.is_empty() {
                println!("usage: run <program>");
            } else {
                run_application(program);
            }
        }
        _ => run_application(command),
    }
}

fn read_line(line: &mut String, swallow_lf: &mut bool) {
    line.clear();
    loop {
        let byte = getchar();
        if *swallow_lf {
            *swallow_lf = false;
            if byte == LF {
                continue;
            }
        }
        match byte {
            LF | CR => {
                println!("");
                *swallow_lf = byte == CR;
                return;
            }
            BS | DL => {
                if line.pop().is_some() {
                    print!("{}{}{}", BS as char, ' ', BS as char);
                }
            }
            32..=126 => {
                let ch = byte as char;
                if line.len() < MAX_LINE {
                    line.push(ch);
                    print!("{}", ch);
                }
            }
            _ => {}
        }
    }
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    println!("rCore user shell (type 'help' for commands)");
    let mut line = String::with_capacity(MAX_LINE);
    let mut history: Vec<String> = Vec::new();
    let mut regions: Vec<VmRegion> = Vec::new();
    let mut swallow_lf = false;
    print!(">> ");
    loop {
        read_line(&mut line, &mut swallow_lf);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            print!(">> ");
            continue;
        }
        if trimmed == "history" {
            for (index, entry) in history.iter().enumerate() {
                println!("{:3}  {}", index + 1, entry);
            }
            print!(">> ");
            continue;
        }
        if trimmed == "quit" || trimmed == "shell-exit" {
            println!("shell: bye");
            return 0;
        }
        if history.len() == HISTORY_LIMIT {
            history.remove(0);
        }
        history.push(String::from(trimmed));
        execute_line(trimmed, &mut regions);
        print!(">> ");
    }
}
