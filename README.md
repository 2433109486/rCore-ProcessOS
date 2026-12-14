# rCore ProcessOS：进程调度、地址空间与用户态 Shell

本项目基于清华大学 `rCore-Tutorial-v3` 的 `ch5`（ProcessOS，提交
`a55bd5598a19cd5878af9bd8211540cff48dd4d1`）扩展实现，目标平台为
`riscv64gc-unknown-none-elf`，运行环境为 QEMU `virt`。

在保留 ch5 `fork/exec/waitpid`、时间片轮转调度和 Sv39 地址空间的基础上，
本项目增加了按进程管理的动态匿名映射、映射解除与物理页回收、进程快照系统调用、
用户态动态内存管理模块、功能更完整的用户态 shell，以及计算器等用户程序。

## 功能概览

- 进程与地址空间绑定：`TaskControlBlock` 同时持有调度上下文和 `MemorySet`。
  时间片中断触发轮转调度，每次进入用户态时恢复当前进程自己的页表。
- 动态虚拟空间：新增 `mmap(222)` 与 `munmap(215)`。支持内核自动选择地址、
  指定空闲地址、按页清零、权限控制、部分解除映射、VA 分裂和物理页回收。
- fork 隔离：`fork` 会复制 ELF、用户栈和动态映射；父子进程修改各自的映射页
  不会互相影响。`exec` 替换地址空间，进程退出时统一回收地址空间资源。
- 进程/地址空间联合观测：新增 `list_procs(223)`，`ps` 可显示 PID、父进程、
  调度状态、常驻用户页数、动态映射页数和退出码。
- `dymanic` 模块：按要求保留拼写 `dymanic`。内核侧公共策略模块位于仓库根部
  `dymanic/`，用户态安全封装位于 `user/src/dymanic/`，目录内均由多个 `.rs`
  文件组成。
- 用户态 shell：支持内建命令、历史记录、回退编辑、应用启动、进程查看，
  并可直接在 shell 中 `map` / `unmap` 虚拟空间。
- 用户态应用：新增整数计算器 `calculator`、动态内存测试 `mmap_test`、
  系统信息查看器 `sysinfo`，并保留 ch5 原有的 `forktest`、`matrix` 等应用。

## 系统工程结构

```text
rCore-ProcessOS/
├── dymanic/                       # 内核侧动态地址空间策略模块
│   ├── mod.rs                     # 常量、页对齐工具、模块导出
│   ├── allocator.rs               # 每进程虚拟地址分配器与冲突检测
│   └── region.rs                  # 动态映射元数据与区间切分
├── os/
│   ├── build.rs                   # 打包用户应用到内核
│   └── src/
│       ├── main.rs                # 通过 #[path] 引入根部 dymanic
│       ├── mm/memory_set.rs       # mmap/munmap、页表、split、TLB 刷新
│       ├── mm/frame_allocator.rs  # 物理页帧分配与回收
│       ├── syscall/
│       │   ├── mod.rs             # 6 参数系统调用分发
│       │   ├── memory.rs          # sys_mmap / sys_munmap
│       │   └── process.rs         # fork/exec/waitpid/list_procs
│       ├── task/
│       │   ├── task.rs            # TCB = 调度上下文 + MemorySet
│       │   ├── manager.rs         # 就绪队列、进程表、快照
│       │   └── processor.rs       # 当前进程与 idle 调度切换
│       └── trap/mod.rs            # 向 syscall 传递 a0-a5 六个参数
├── user/
│   └── src/
│       ├── dymanic/               # 用户态动态内存模块
│       │   ├── mod.rs             # 权限/标志常量与导出
│       │   ├── mapping.rs         # mmap/munmap 薄封装
│       │   ├── region.rs          # RAII 的 VmRegion
│       │   └── allocator.rs       # 多映射 DynamicAllocator
│       ├── syscall.rs             # 6 参数 ecall 与 ProcInfo ABI
│       ├── lib.rs                 # mmap/munmap/list_procs 用户接口
│       └── bin/
│           ├── user_shell.rs      # 用户态 shell
│           ├── calculator.rs      # 整数表达式计算器
│           ├── mmap_test.rs       # 动态空间、区间分裂、fork 隔离测试
│           └── sysinfo.rs         # 进程与地址空间概览
├── bootloader/rustsbi-qemu.bin
└── artifacts/os.bin               # 已编译好的 RISC-V 内核镜像
```

## 进程调度与地址空间如何结合

1. `TaskControlBlock` 保存 `TaskContext`（内核调度上下文）、`TrapContext`
   所在的物理页和 `MemorySet`（页表、映射区、动态地址分配器）。
2. `TaskManager` 使用 FIFO 就绪队列实现时间片轮转；`Processor` 保存当前进程。
3. 时钟中断或 `yield` 将当前进程放回就绪队列；`__switch` 切回 idle 控制流后
   选择下一进程。
4. 下一次返回用户态时，`trap_return` 通过 `current_user_token()` 取出当前
   进程的 `satp`，写入页表根并执行 `sfence.vma`，因此调度切换与地址空间切换
   是同一个原子流程。
5. `fork` 复制父进程的 `MemorySet`，包括动态映射区和每个已映射页的物理帧；
   `exec` 构造新 ELF 的 `MemorySet` 并整体替换；退出时清空映射区并回收物理帧，
   僵尸进程被父进程 `waitpid` 回收后释放页表页。
6. `PROCESS_TABLE` 用弱引用记录所有曾进入调度器的进程，`list_procs` 在不破坏
   调度队列的情况下生成进程快照，并读取该进程 `MemorySet` 的页统计。

## 新增系统调用

调用约定遵循 rCore/RISC-V：系统调用号放在 `a7`，参数依次放在 `a0-a5`，
返回值放在 `a0`。为此 trap 分发由 3 参数扩展为 6 参数。

| 编号 | 名称 | 参数 | 返回值与说明 |
| ---: | --- | --- | --- |
| 215 | `munmap` | `addr, len` | 成功返回 `0`，失败返回 `-1`。只解除进程通过 `mmap` 创建的动态区域，支持部分解除并切分 VMA。 |
| 222 | `mmap` | `addr, len, prot, flags, fd, offset` | 成功返回页对齐虚拟地址，失败返回 `-1`。当前实现支持匿名私有映射：`flags = MAP_PRIVATE \| MAP_ANONYMOUS`、`fd = -1`、`offset = 0`。 |
| 223 | `list_procs` | `buf, max` | 返回写入 `ProcInfo` 的记录数，失败返回 `-1`。每条记录为 6 个 `i32`：`pid, parent, state, pages, dynamic_pages, exit_code`。 |

`mmap` 权限位：

- `PROT_READ = 1`
- `PROT_WRITE = 2`（Sv39 不允许 `W=1,R=0`，内核会为可写页同时设置 `R`）
- `PROT_EXEC = 4`

长度会向上取整到 4096 字节；`addr == 0` 时由进程自己的
`VirtualAddressAllocator` 从 `0x1000_0000` 开始在空闲区间中选择地址。
映射失败（包括物理帧不足）会回滚已经建立的页表项和页帧。

## `dymanic` 动态分配模块

### 内核侧：`dymanic/`

- `mod.rs`：定义用户 mmap 地址窗口、权限位、映射标志以及页对齐函数。
- `allocator.rs`：`VirtualAddressAllocator` 根据当前 `MemorySet` 的全部占用区
  寻找首个足够大的空洞；支持指定地址的冲突检查。
- `region.rs`：`DynamicRegion` 记录映射地址、长度、权限，并能在 `munmap`
  后保留左右剩余区间。

页框分配、PTE 修改、TLB 刷新与真实映射区拆分在
`os/src/mm/memory_set.rs` 中完成；根目录 `dymanic` 子模块被
`os/src/main.rs` 直接编译进内核，并非仅用于说明的样例文件。

### 用户侧：`user/src/dymanic/`

- `mapping.rs`：`anonymous`、`anonymous_at`、`release` 原始接口。
- `region.rs`：`VmRegion` 在 `Drop` 时自动 `munmap`，并安全借用已映射字节。
- `allocator.rs`：`DynamicAllocator` 管理一个应用拥有的多个映射及总字节数。

## 用户态 Shell

执行 `user_shell` 后出现 `>>` 提示符。支持退格键/Delete 和 `\r\n`/`\n` 换行。

| 命令 | 作用 |
| --- | --- |
| `help` 或 `?` | 显示帮助 |
| `apps` 或 `ls` | 列出内核打包的用户程序 |
| `ps` | 调用 `list_procs`，显示进程调度状态及地址空间页数 |
| `history` | 显示最近 16 条命令 |
| `echo <text>` | 输出文本 |
| `clear` | ANSI 清屏 |
| `map [pages]` | 在当前 shell 进程内调用 `mmap` 分配 1～256 个可读写匿名页 |
| `mappings` | 列出 shell 当前持有的动态映射 |
| `unmap <addr\|index>` | 通过 `munmap` 释放指定映射，物理页会被回收 |
| `calc` | 启动用户态整数计算器 |
| `mmap-test` | 启动动态映射与 fork 隔离测试 |
| `sysinfo` | 启动进程和地址空间概览程序 |
| `run <program>` | 按名称运行用户程序 |
| `<program>` | 直接按名称运行用户程序，如 `forktest`、`hello_world` |
| `quit` 或 `shell-exit` | 退出 shell |

示例：

```text
>> map 4
mapped 0x10000000, 4 page(s), index 1
>> mappings
 IDX  START       PAGES  PROT
   1  0x10000000      4  RW
>> ps
 PID  PPID  STATE    PAGES  MMAP  EXIT
   1     0  READY       10     0     0
   2     1  RUNNING     18     4     0
>> unmap 0x10000000
unmapped 0x10000000, 4 page(s)
>> ps
 PID  PPID  STATE    PAGES  MMAP  EXIT
   1     0  READY       10     0     0
   2     1  RUNNING     14     0     0
```

## 用户态应用

### `calculator`

递归下降解析器，支持 64 位有符号整数、空格、一元正负号、括号及
`+ - * / %`。所有运算使用 `checked_*`，能报告整数溢出、除零和语法错误。
输入 `q`、`quit` 或 `exit` 返回 shell。

```text
>> calc
calc> (12+8)*3-4/2
= 58
calc> 10/(3-3)
error: division error
calc> q
```

### `mmap_test`

自动验证：

1. 多页匿名映射清零、写入、释放、指定地址复用；
2. `VmRegion` 的 RAII 自动释放与冲突地址拒绝；
3. `fork` 后动态映射被复制且父子物理页隔离；
4. 解除中间一页后区间分裂为左右两块，空洞可重新映射。

### `sysinfo`

打印当前 PID、启动以来毫秒数，并调用 `list_procs` 展示进程状态、总用户页数
及动态映射页数。

## 构建与运行

### Linux / macOS / WSL

按 rCore 教程安装 Rust 稳定工具链、`riscv64gc-unknown-none-elf` 目标、
`cargo-binutils` 与 QEMU 后执行：

```bash
cd rCore-ProcessOS/os
make run
```

只构建内核：

```bash
cd rCore-ProcessOS/user
cargo build --release
cd ../os
cp src/linker-qemu.ld src/linker.ld
cargo build --release
```

### 直接运行预编译镜像

仓库包含已测试的 `artifacts/os.bin`。安装 QEMU 后可以执行：

```bash
qemu-system-riscv64 \
  -machine virt -nographic \
  -bios bootloader/rustsbi-qemu.bin \
  -device loader,file=artifacts/os.bin,addr=0x80200000
```

进入 shell 后按 `Ctrl+A`，再按 `x` 退出 QEMU。

## 已完成验证

- 用户库与全部用户应用：`cargo build --release` 通过，无编译警告。
- 内核：`cargo build --release` 通过；启用 `#![deny(warnings)]` 时零警告。
- QEMU 实际启动并进入用户态 shell。
- shell 内执行 `map 4` 后 `ps` 显示 `MMAP=4`，`unmap 0x10000000`
  后恢复为 `MMAP=0`，总用户页数同步减少 4。
- `mmap-test` 的四组测试全部输出 `ok`，最终输出 `mmap_test passed!`。
- 计算器验证了 `(12+8)*3-4/2 == 58`、`-(5+7)*2%5 == -4` 以及除零错误。
- 原生 `forktest` 的 30 个子进程创建、调度和回收全部通过。

## 与官方 ch5 的对应关系

工程沿用官方 ch5 的启动、SBI、设备树、中断、Sv39 页表、ELF 加载、
RustSBI 引导镜像和 `fork/exec/waitpid` 主路径；新增代码集中在
`dymanic/`、`user/src/dymanic/`、`os/src/syscall/memory.rs`、
`os/src/mm/memory_set.rs`、`os/src/task/manager.rs` 和新增用户程序中。
