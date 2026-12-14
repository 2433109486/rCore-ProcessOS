//!Implementation of [`TaskManager`]
use super::TaskControlBlock;
use crate::sync::UPSafeCell;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::sync::{Arc, Weak};
use lazy_static::*;
///A array of `TaskControlBlock` that is thread-safe
pub struct TaskManager {
    ready_queue: VecDeque<Arc<TaskControlBlock>>,
}

/// A simple FIFO scheduler.
impl TaskManager {
    ///Creat an empty TaskManager
    pub fn new() -> Self {
        Self {
            ready_queue: VecDeque::new(),
        }
    }
    ///Add a task to `TaskManager`
    pub fn add(&mut self, task: Arc<TaskControlBlock>) {
        self.ready_queue.push_back(task);
    }
    ///Remove the first task and return it,or `None` if `TaskManager` is empty
    pub fn fetch(&mut self) -> Option<Arc<TaskControlBlock>> {
        self.ready_queue.pop_front()
    }
}

lazy_static! {
    pub static ref TASK_MANAGER: UPSafeCell<TaskManager> =
        unsafe { UPSafeCell::new(TaskManager::new()) };
    static ref PROCESS_TABLE: UPSafeCell<BTreeMap<usize, Weak<TaskControlBlock>>> =
        unsafe { UPSafeCell::new(BTreeMap::new()) };
}
///Interface offered to add task
pub fn add_task(task: Arc<TaskControlBlock>) {
    PROCESS_TABLE
        .exclusive_access()
        .insert(task.getpid(), Arc::downgrade(&task));
    TASK_MANAGER.exclusive_access().add(task);
}
///Interface offered to pop the first task
pub fn fetch_task() -> Option<Arc<TaskControlBlock>> {
    TASK_MANAGER.exclusive_access().fetch()
}

/// Immutable snapshot of one process, used by the `list_procs` syscall.
pub struct ProcessSnapshot {
    /// Process identifier.
    pub pid: usize,
    /// Parent process identifier, or zero for the root process.
    pub parent: usize,
    /// Zero = ready, one = running, two = zombie.
    pub state: usize,
    /// Resident user pages (ELF, stack, and dynamic mappings).
    pub pages: usize,
    /// Resident pages created by `mmap`.
    pub dynamic_pages: usize,
    /// Exit code once the process becomes a zombie.
    pub exit_code: i32,
}

fn process_snapshot(task: &Arc<TaskControlBlock>) -> ProcessSnapshot {
    use super::TaskStatus;

    let inner = task.inner_exclusive_access();
    let parent = inner
        .parent
        .as_ref()
        .and_then(Weak::upgrade)
        .map(|parent| parent.getpid())
        .unwrap_or(0);
    let state = match inner.task_status {
        TaskStatus::Ready => 0,
        TaskStatus::Running => 1,
        TaskStatus::Zombie => 2,
    };
    ProcessSnapshot {
        pid: task.getpid(),
        parent,
        state,
        pages: inner.memory_set.user_page_count(),
        dynamic_pages: inner.memory_set.dynamic_page_count(),
        exit_code: inner.exit_code,
    }
}

/// Return live task snapshots ordered by process identifier.
pub fn process_snapshots() -> alloc::vec::Vec<ProcessSnapshot> {
    let tasks: alloc::vec::Vec<Arc<TaskControlBlock>> = {
        let mut table = PROCESS_TABLE.exclusive_access();
        table.retain(|_, task| task.strong_count() > 0);
        table.values().filter_map(Weak::upgrade).collect()
    };
    tasks.iter().map(process_snapshot).collect()
}
