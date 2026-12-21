//! Processes, capabilities and message passing.
//!
//! Every program runs in its own address space and can only act through
//! capabilities: unforgeable permissions kept in numbered slots that only the
//! kernel can change. A program names a slot when it asks for something; an
//! empty slot, or a capability without the right permission, is refused and
//! written to the audit log.
//!
//! Programs talk only by synchronous messages through endpoints: a client
//! `call`s an endpoint and waits, a service `recv`s on it, then `reply`s.
//! The kernel copies each message between the two address spaces, so no
//! program ever sees another's memory. A reply can also lend the client a
//! copy of one of the service's capabilities, which the service can later
//! take back with `revoke`.
//!
//! A timer interrupt lets the kernel take the CPU back from any program, and
//! a program can be given a CPU time limit.

use core::fmt::Write;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::gdt::{USER_CODE, USER_DATA};
use crate::interrupts::{TrapFrame, UserFault};
use crate::memory::paging::{AddressSpace, NO_EXECUTE, USER, USER_TOP, WRITABLE};
use crate::memory::{PAGE_SIZE, frames, phys_to_virt};
use crate::sync::SpinLock;
use crate::{console, kprintln};

pub const MAX_PROCESSES: usize = 8;
pub const SLOTS: usize = 16;
const MAX_MESSAGE: usize = 256;
/// "No capability" when a slot argument is optional.
const NO_SLOT: u64 = u64::MAX;

const USER_STACK_TOP: u64 = 0x0000_7FFF_FFFF_0000;
const USER_STACK_PAGES: u64 = 16; // 64 KiB

// System call numbers.
const SYS_EXIT: u64 = 0;
const SYS_LOG: u64 = 1;
const SYS_CALL: u64 = 2;
const SYS_RECV: u64 = 3;
const SYS_REPLY: u64 = 4;
const SYS_YIELD: u64 = 5;
const SYS_REVOKE: u64 = 6;
const SYS_READ: u64 = 7;
const SYS_WRITE: u64 = 8;
const SYS_PROCESSES: u64 = 9;
const SYS_UPTIME: u64 = 10;
const SYS_INSPECT: u64 = 11;

/// Largest process report `processes` returns.
const REPORT_MAX: usize = 1024;

// Errors returned to programs.
const NO_CAPABILITY: i64 = -1;
const NOT_PERMITTED: i64 = -2;
const BAD_ADDRESS: i64 = -3;
const TOO_LONG: i64 = -4;
const NOT_IN_CALL: i64 = -5;
const PEER_DIED: i64 = -6;
const UNKNOWN_CALL: i64 = -7;

pub const SEND: u8 = 1;
pub const RECEIVE: u8 = 2;

/// User flags a program may keep; the kernel always sets bit 1 and IF.
const USER_FLAGS: u64 = 0xCD5;
const FLAGS_ALWAYS: u64 = 0x202;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// May write to the system log.
    Log,
    /// May use message endpoint `id` with the given rights.
    Endpoint { id: u8, rights: u8 },
    /// May read keys and write text straight to the screen.
    Console,
    /// May see the list of running programs.
    SystemInfo,
}

impl Capability {
    fn describe(self) -> &'static str {
        match self {
            Capability::Log => "a Log capability",
            Capability::Endpoint { .. } => "an endpoint capability",
            Capability::Console => "a Console capability",
            Capability::SystemInfo => "a SystemInfo capability",
        }
    }

    /// Packs a capability into a number for `inspect`: kind in the low
    /// byte (1 Log, 2 Endpoint, 3 Console, 4 SystemInfo), then the endpoint
    /// id and rights.
    fn encode(self) -> i64 {
        match self {
            Capability::Log => 1,
            Capability::Endpoint { id, rights } => 2 | (id as i64) << 8 | (rights as i64) << 16,
            Capability::Console => 3,
            Capability::SystemInfo => 4,
        }
    }
}

/// A capability in a slot, and where it was copied from (if it was lent).
#[derive(Clone, Copy)]
struct Slot {
    cap: Capability,
    origin: Option<(usize, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ready,
    /// Waiting in `recv` for a message on an endpoint.
    Receiving {
        endpoint: u8,
        buffer: u64,
        capacity: u64,
    },
    /// Waiting in `call` for a service to pick up its message.
    Calling {
        endpoint: u8,
        reply: Reply,
    },
    /// Message delivered; waiting for the service's reply.
    AwaitingReply {
        server: usize,
        reply: Reply,
    },
    /// Waiting in `read` for keys.
    Reading {
        buffer: u64,
        capacity: u64,
    },
    Exited(i64),
    /// Stopped after a crash.
    Killed,
    /// Stopped after using up its CPU time limit.
    TimedOut,
}

/// Where a caller wants its reply (and any lent capability) to go.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Reply {
    buffer: u64,
    capacity: u64,
    cap_slot: u64,
}

pub struct Process {
    pub name: &'static str,
    space: Option<AddressSpace>,
    context: TrapFrame,
    pub state: State,
    caps: [Option<Slot>; SLOTS],
    /// The client this process must answer next (set by `recv`).
    reply_to: Option<usize>,
    message: [u8; MAX_MESSAGE],
    message_len: usize,
    /// Timer ticks this program has used, and its limit (if any).
    ticks: u64,
    tick_limit: Option<u64>,
    /// Order in which programs ended (0 = still running).
    ended: u64,
}

/// How a program ended, for the boot tests.
#[derive(Clone, Copy)]
pub struct Outcome {
    pub name: &'static str,
    pub state: State,
    pub ended: u64,
}

struct Table {
    procs: [Option<Process>; MAX_PROCESSES],
    current: usize,
    ended: u64,
}

static TABLE: SpinLock<Table> = SpinLock::new(Table {
    procs: [const { None }; MAX_PROCESSES],
    current: 0,
    ended: 0,
});

/// Requests that were refused, for the audit log and the self-tests.
pub static DENIALS: AtomicU64 = AtomicU64::new(0);
/// Times the timer took the CPU from one program and gave it to another.
pub static PREEMPTIONS: AtomicU64 = AtomicU64::new(0);

fn audit(name: &str, what: &str) {
    DENIALS.fetch_add(1, Ordering::Relaxed);
    crate::set_color(console::WARN);
    kprintln!("[audit] {name}: {what}");
    crate::set_color(console::TEXT);
}

/// Loads a program and gives it exactly the listed capabilities.
pub fn spawn(
    name: &'static str,
    image: &[u8],
    grants: &[(usize, Capability)],
    tick_limit: Option<u64>,
    kernel: &AddressSpace,
) -> Result<usize, &'static str> {
    TABLE.lock().spawn(name, image, grants, tick_limit, kernel)
}

/// A program the kernel starts once the first ones are done.
pub struct Next {
    pub name: &'static str,
    pub image: &'static [u8],
    pub grants: &'static [(usize, Capability)],
}

impl Table {
    fn spawn(
        &mut self,
        name: &'static str,
        image: &[u8],
        grants: &[(usize, Capability)],
        tick_limit: Option<u64>,
        kernel: &AddressSpace,
    ) -> Result<usize, &'static str> {
        let mut space = AddressSpace::new_user(kernel).ok_or("out of memory")?;
        let entry = crate::elf::load(&mut space, image)?;
        for i in 0..USER_STACK_PAGES {
            let frame = frames::alloc().ok_or("out of memory")?;
            let page = USER_STACK_TOP - (i + 1) * PAGE_SIZE;
            space.map_4k(page, frame, USER | WRITABLE | NO_EXECUTE);
        }
        let mut caps = [None; SLOTS];
        for &(slot, cap) in grants {
            caps[slot] = Some(Slot { cap, origin: None });
        }
        let context = TrapFrame {
            rip: entry,
            cs: USER_CODE as u64,
            rflags: FLAGS_ALWAYS,
            rsp: USER_STACK_TOP,
            ss: USER_DATA as u64,
            ..TrapFrame::default()
        };
        let t = self;
        let pid = t
            .procs
            .iter()
            .position(Option::is_none)
            .ok_or("process table full")?;
        t.procs[pid] = Some(Process {
            name,
            space: Some(space),
            context,
            state: State::Ready,
            caps,
            reply_to: None,
            message: [0; MAX_MESSAGE],
            message_len: 0,
            ticks: 0,
            tick_limit,
            ended: 0,
        });
        let limit = if tick_limit.is_some() {
            " (time limited)"
        } else {
            ""
        };
        kprintln!(
            "[kernel] started {name} (process {pid}) with {} capabilities{limit}",
            grants.len()
        );
        Ok(pid)
    }
}

/// Starts running user programs. Never returns.
pub fn start() -> ! {
    let mut frame = TrapFrame::default();
    {
        let mut t = TABLE.lock();
        t.current = MAX_PROCESSES - 1;
        t.schedule(&mut frame, false);
    }
    crate::syscall::enter_user(&frame);
}

/// Handles a system call from the current process.
pub fn syscall(frame: &mut TrapFrame) {
    let mut t = TABLE.lock();
    let cur = t.current;
    let (a, b, c, d, e, f) = (
        frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8, frame.r9,
    );
    match frame.rax {
        SYS_EXIT => {
            let name = t.proc(cur).name;
            kprintln!("[kernel] {name} finished with code {}", a as i64);
            t.end(cur, State::Exited(a as i64));
            t.schedule(frame, false);
        }
        SYS_LOG => frame.rax = t.sys_log(cur, a, b, c) as u64,
        SYS_CALL => {
            let reply = Reply {
                buffer: d,
                capacity: e,
                cap_slot: f,
            };
            t.sys_call(frame, cur, a, b, c, reply);
        }
        SYS_RECV => t.sys_recv(frame, cur, a, b, c),
        SYS_REPLY => frame.rax = t.sys_reply(cur, a, b, c) as u64,
        SYS_YIELD => {
            frame.rax = 0;
            t.schedule(frame, true);
        }
        SYS_REVOKE => frame.rax = t.sys_revoke(cur, a) as u64,
        SYS_READ => t.sys_read(frame, cur, a, b, c),
        SYS_WRITE => frame.rax = t.sys_write(cur, a, b, c) as u64,
        SYS_PROCESSES => frame.rax = t.sys_processes(cur, a, b, c) as u64,
        SYS_UPTIME => frame.rax = crate::apic::uptime_ms(),
        SYS_INSPECT => {
            frame.rax = match t.proc(cur).caps.get(a as usize) {
                None => NO_CAPABILITY,
                Some(None) => 0,
                Some(Some(slot)) => slot.cap.encode() | (slot.origin.is_some() as i64) << 24,
            } as u64
        }
        _ => {
            let name = t.proc(cur).name;
            audit(name, "made an unknown system call");
            frame.rax = UNKNOWN_CALL as u64;
        }
    }
}

/// The timer fired while a program was running: charge it one tick, stop
/// it if it went over its limit, and let the next program run.
pub fn timer_tick(frame: &mut TrapFrame) {
    let mut t = TABLE.lock();
    t.deliver_input();
    let cur = t.current;
    let p = t.proc(cur);
    p.ticks += 1;
    if p.tick_limit.is_some_and(|limit| p.ticks > limit) {
        let name = p.name;
        crate::set_color(console::WARN);
        kprintln!("[kernel] {name} used up its CPU time limit and was stopped");
        crate::set_color(console::TEXT);
        t.end(cur, State::TimedOut);
        t.schedule(frame, false);
        return;
    }
    t.schedule(frame, true);
    if t.current != cur {
        PREEMPTIONS.fetch_add(1, Ordering::Relaxed);
    }
}

/// A user program crashed: stop it and run something else.
pub fn user_exception(frame: &mut TrapFrame, fault: UserFault) {
    let mut t = TABLE.lock();
    let cur = t.current;
    let name = t.proc(cur).name;
    crate::set_color(console::WARN);
    if fault.kernel_memory {
        kprintln!("[kernel] {name} crashed: it {} kernel memory", fault.what);
    } else {
        kprintln!(
            "[kernel] {name} crashed: it {} {:#x}",
            fault.what,
            fault.address
        );
    }
    kprintln!("[kernel] {name} was stopped. Everything else keeps running.");
    crate::set_color(console::TEXT);
    t.end(cur, State::Killed);
    t.schedule(frame, false);
}

impl Table {
    fn proc(&mut self, pid: usize) -> &mut Process {
        self.procs[pid].as_mut().expect("no such process")
    }

    fn cap(&mut self, pid: usize, slot: u64) -> Option<Capability> {
        self.proc(pid)
            .caps
            .get(slot as usize)
            .copied()
            .flatten()
            .map(|s| s.cap)
    }

    /// Saves the current program (if `save`), then loads the next ready one
    /// into `frame`. When nothing is ready, user programs are done.
    fn schedule(&mut self, frame: &mut TrapFrame, save: bool) {
        if save {
            let cur = self.current;
            self.proc(cur).context = frame.clone();
        }
        loop {
            if self.run_next_ready(frame) {
                return;
            }
            if self
                .procs
                .iter()
                .flatten()
                .any(|p| matches!(p.state, State::Reading { .. }))
            {
                self.wait_for_input();
                continue;
            }
            let next = self.report_done();
            let started = next.and_then(|next| {
                let space = crate::KERNEL_SPACE.lock();
                self.spawn(
                    next.name,
                    next.image,
                    next.grants,
                    None,
                    space.as_ref().unwrap(),
                )
                .ok()
            });
            if started.is_none() {
                crate::halt_after_programs();
            }
        }
    }

    /// Loads the next ready program after the current one into `frame`.
    fn run_next_ready(&mut self, frame: &mut TrapFrame) -> bool {
        for step in 1..=MAX_PROCESSES {
            let pid = (self.current + step) % MAX_PROCESSES;
            let Some(p) = self.procs[pid].as_ref() else {
                continue;
            };
            if p.state != State::Ready {
                continue;
            }
            *frame = p.context.clone();
            // Never let a saved frame carry privileged flags or segments.
            frame.rflags = (frame.rflags & USER_FLAGS) | FLAGS_ALWAYS;
            frame.cs = USER_CODE as u64;
            frame.ss = USER_DATA as u64;
            // SAFETY: a process's tables map the shared kernel half.
            unsafe { p.space.as_ref().unwrap().activate() };
            self.current = pid;
            return true;
        }
        false
    }

    /// Nothing can run until a key arrives: sleep until the next timer
    /// tick, check for input, and repeat.
    fn wait_for_input(&mut self) {
        crate::activate_kernel_space();
        loop {
            crate::input::poll();
            if self.deliver_input() {
                return;
            }
            // SAFETY: only the timer interrupts us here. Its handler takes no
            // locks when it interrupts the kernel, so holding the table is safe.
            unsafe { core::arch::asm!("sti", "hlt", "cli", options(nomem, nostack)) };
        }
    }

    /// Hands queued keys to a program waiting in `read`. Returns true if a
    /// program was woken.
    fn deliver_input(&mut self) -> bool {
        if !crate::input::available() {
            return false;
        }
        for p in self.procs.iter_mut().flatten() {
            let State::Reading { buffer, capacity } = p.state else {
                continue;
            };
            let mut bytes = [0u8; MAX_MESSAGE];
            let want = (capacity as usize).min(MAX_MESSAGE);
            let n = crate::input::take(&mut bytes[..want]);
            let space = p.space.as_ref().unwrap();
            p.context.rax = match copy_to_user(space, buffer, &bytes[..n]) {
                Ok(()) => n as u64,
                Err(()) => BAD_ADDRESS as u64,
            };
            p.state = State::Ready;
            return true;
        }
        false
    }

    /// Every program has finished or is waiting for a message. Reports
    /// this and asks what to start next.
    fn report_done(&mut self) -> Option<Next> {
        let idle = self
            .procs
            .iter()
            .flatten()
            .filter(|p| matches!(p.state, State::Receiving { .. }))
            .count();
        kprintln!("[kernel] All programs are done. {idle} service(s) idle, waiting for requests.");
        let mut outcomes = [None; MAX_PROCESSES];
        for (slot, p) in outcomes.iter_mut().zip(self.procs.iter()) {
            *slot = p.as_ref().map(|p| Outcome {
                name: p.name,
                state: p.state,
                ended: p.ended,
            });
        }
        crate::after_programs(&outcomes)
    }

    /// Ends a process, frees its memory and wakes anyone waiting on it.
    fn end(&mut self, pid: usize, state: State) {
        // Anything this program lent out stops working when it ends.
        for slot in 0..SLOTS {
            self.revoke_lent(pid, slot);
        }
        self.ended += 1;
        let order = self.ended;
        let p = self.proc(pid);
        p.state = state;
        p.ended = order;
        p.caps = [None; SLOTS];
        if let Some(space) = p.space.take() {
            // Switch to the kernel's own tables before freeing these.
            crate::activate_kernel_space();
            space.destroy_user();
        }
        for other in self.procs.iter_mut().flatten() {
            if let State::AwaitingReply { server, .. } = other.state
                && server == pid
            {
                other.context.rax = PEER_DIED as u64;
                other.state = State::Ready;
            }
        }
    }

    /// Removes every capability copied (directly or indirectly) from
    /// `(pid, slot)`. Returns how many were removed.
    fn revoke_lent(&mut self, pid: usize, slot: usize) -> u64 {
        let mut pending = [(0usize, 0usize); MAX_PROCESSES * SLOTS];
        let mut len = 1;
        pending[0] = (pid, slot);
        let mut removed = 0;
        while len > 0 {
            len -= 1;
            let origin = pending[len];
            for (holder, p) in self.procs.iter_mut().enumerate() {
                let Some(p) = p else { continue };
                for (s, entry) in p.caps.iter_mut().enumerate() {
                    if entry.is_some_and(|e| e.origin == Some(origin)) {
                        *entry = None;
                        removed += 1;
                        pending[len] = (holder, s);
                        len += 1;
                    }
                }
            }
        }
        removed
    }

    /// Looks up an endpoint capability, auditing refusals.
    fn endpoint(&mut self, pid: usize, slot: u64, right: u8) -> Result<u8, i64> {
        let (no_cap, no_right) = if right == SEND {
            (
                "call refused: it holds no endpoint capability in that slot",
                "call refused: its capability doesn't allow sending",
            )
        } else {
            (
                "listen refused: it holds no endpoint capability in that slot",
                "listen refused: its capability allows sending, not listening",
            )
        };
        let name = self.proc(pid).name;
        match self.cap(pid, slot) {
            Some(Capability::Endpoint { id, rights }) if rights & right != 0 => Ok(id),
            Some(Capability::Endpoint { .. }) => {
                audit(name, no_right);
                Err(NOT_PERMITTED)
            }
            _ => {
                audit(name, no_cap);
                Err(NO_CAPABILITY)
            }
        }
    }

    fn sys_log(&mut self, pid: usize, slot: u64, ptr: u64, len: u64) -> i64 {
        if self.cap(pid, slot) != Some(Capability::Log) {
            audit(
                self.proc(pid).name,
                "log refused: it holds no Log capability in that slot",
            );
            return NO_CAPABILITY;
        }
        if len as usize > MAX_MESSAGE {
            return TOO_LONG;
        }
        let p = self.proc(pid);
        let mut buffer = [0u8; MAX_MESSAGE];
        let text = &mut buffer[..len as usize];
        if copy_from_user(p.space.as_ref().unwrap(), ptr, text).is_err() {
            return BAD_ADDRESS;
        }
        for byte in text.iter_mut() {
            if !(0x20..0x7F).contains(byte) {
                *byte = b'?';
            }
        }
        kprintln!("[{}] {}", p.name, core::str::from_utf8(text).unwrap_or("?"));
        0
    }

    fn sys_call(
        &mut self,
        frame: &mut TrapFrame,
        cur: usize,
        slot: u64,
        ptr: u64,
        len: u64,
        reply: Reply,
    ) {
        let endpoint = match self.endpoint(cur, slot, SEND) {
            Ok(id) => id,
            Err(e) => {
                frame.rax = e as u64;
                return;
            }
        };
        if len as usize > MAX_MESSAGE {
            frame.rax = TOO_LONG as u64;
            return;
        }
        let p = self.proc(cur);
        let mut message = [0u8; MAX_MESSAGE];
        if copy_from_user(p.space.as_ref().unwrap(), ptr, &mut message[..len as usize]).is_err() {
            frame.rax = BAD_ADDRESS as u64;
            return;
        }
        p.message[..len as usize].copy_from_slice(&message[..len as usize]);
        p.message_len = len as usize;

        // Is a service already waiting on this endpoint?
        let waiting = self.procs.iter().position(|p| {
            p.as_ref().is_some_and(
                |p| matches!(p.state, State::Receiving { endpoint: e, .. } if e == endpoint),
            )
        });
        if let Some(server) = waiting {
            let s = self.proc(server);
            let State::Receiving {
                buffer, capacity, ..
            } = s.state
            else {
                unreachable!()
            };
            let n = len.min(capacity) as usize;
            let delivered = copy_to_user(s.space.as_ref().unwrap(), buffer, &message[..n]).is_ok();
            s.context.rax = if delivered {
                n as u64
            } else {
                BAD_ADDRESS as u64
            };
            s.state = State::Ready;
            s.reply_to = delivered.then_some(cur);
            self.proc(cur).state = State::AwaitingReply { server, reply };
        } else {
            self.proc(cur).state = State::Calling { endpoint, reply };
        }
        self.schedule(frame, true);
    }

    fn sys_recv(
        &mut self,
        frame: &mut TrapFrame,
        cur: usize,
        slot: u64,
        buffer: u64,
        capacity: u64,
    ) {
        let endpoint = match self.endpoint(cur, slot, RECEIVE) {
            Ok(id) => id,
            Err(e) => {
                frame.rax = e as u64;
                return;
            }
        };
        // Is a client already waiting with a message?
        let caller = self.procs.iter().position(|p| {
            p.as_ref().is_some_and(
                |p| matches!(p.state, State::Calling { endpoint: e, .. } if e == endpoint),
            )
        });
        if let Some(client) = caller {
            let c = self.proc(client);
            let State::Calling { reply, .. } = c.state else {
                unreachable!()
            };
            let mut message = [0u8; MAX_MESSAGE];
            let n = c.message_len.min(capacity as usize);
            message[..n].copy_from_slice(&c.message[..n]);
            c.state = State::AwaitingReply { server: cur, reply };
            let s = self.proc(cur);
            if copy_to_user(s.space.as_ref().unwrap(), buffer, &message[..n]).is_err() {
                frame.rax = BAD_ADDRESS as u64;
                return;
            }
            s.reply_to = Some(client);
            frame.rax = n as u64;
        } else {
            self.proc(cur).state = State::Receiving {
                endpoint,
                buffer,
                capacity,
            };
            self.schedule(frame, true);
        }
    }

    fn sys_reply(&mut self, cur: usize, ptr: u64, len: u64, lend: u64) -> i64 {
        let Some(client) = self.proc(cur).reply_to else {
            return NOT_IN_CALL;
        };
        if len as usize > MAX_MESSAGE {
            return TOO_LONG;
        }
        let mut message = [0u8; MAX_MESSAGE];
        let s = self.proc(cur);
        if copy_from_user(s.space.as_ref().unwrap(), ptr, &mut message[..len as usize]).is_err() {
            return BAD_ADDRESS;
        }
        let Some(State::AwaitingReply { server, reply }) =
            self.procs[client].as_ref().map(|c| c.state)
        else {
            self.proc(cur).reply_to = None;
            return PEER_DIED;
        };
        if server != cur {
            self.proc(cur).reply_to = None;
            return NOT_IN_CALL;
        }

        // Lending a capability: the server must hold it, and the client must
        // have asked for one in an empty slot.
        let mut lent = None;
        if lend != NO_SLOT {
            let server_name = self.proc(cur).name;
            let Some(cap) = self.cap(cur, lend) else {
                audit(
                    server_name,
                    "lend refused: it holds no capability in that slot",
                );
                return NO_CAPABILITY;
            };
            let target = reply.cap_slot;
            let free =
                (target as usize) < SLOTS && self.proc(client).caps[target as usize].is_none();
            if !free {
                audit(
                    server_name,
                    "lend refused: the client did not offer an empty slot",
                );
                return NOT_PERMITTED;
            }
            lent = Some((cap, target as usize));
        }

        self.proc(cur).reply_to = None;
        let server_name = self.proc(cur).name;
        let c = self.proc(client);
        let n = len.min(reply.capacity) as usize;
        let ok = copy_to_user(c.space.as_ref().unwrap(), reply.buffer, &message[..n]).is_ok();
        c.context.rax = if ok { n as u64 } else { BAD_ADDRESS as u64 };
        c.state = State::Ready;
        if let Some((cap, slot)) = lent {
            c.caps[slot] = Some(Slot {
                cap,
                origin: Some((cur, lend as usize)),
            });
            kprintln!(
                "[kernel] {server_name} lent {} to {} (slot {slot})",
                cap.describe(),
                c.name
            );
        }
        0
    }

    fn console(&mut self, pid: usize, slot: u64, what: &str) -> Result<(), i64> {
        if self.cap(pid, slot) == Some(Capability::Console) {
            return Ok(());
        }
        audit(self.proc(pid).name, what);
        Err(NO_CAPABILITY)
    }

    /// Waits for keys, then copies up to `capacity` of them to `buffer`.
    fn sys_read(
        &mut self,
        frame: &mut TrapFrame,
        cur: usize,
        slot: u64,
        buffer: u64,
        capacity: u64,
    ) {
        let refused = "read refused: it holds no Console capability in that slot";
        if let Err(code) = self.console(cur, slot, refused) {
            frame.rax = code as u64;
            return;
        }
        if capacity == 0 {
            frame.rax = 0;
            return;
        }
        self.proc(cur).state = State::Reading { buffer, capacity };
        if self.deliver_input() {
            // Keys were already waiting: carry on at once.
            let p = self.proc(cur);
            frame.rax = p.context.rax;
            return;
        }
        self.schedule(frame, true);
    }

    /// Writes text straight to the screen and serial port.
    fn sys_write(&mut self, cur: usize, slot: u64, ptr: u64, len: u64) -> i64 {
        let refused = "write refused: it holds no Console capability in that slot";
        if let Err(code) = self.console(cur, slot, refused) {
            return code;
        }
        if len as usize > MAX_MESSAGE {
            return TOO_LONG;
        }
        let mut buffer = [0u8; MAX_MESSAGE];
        let text = &mut buffer[..len as usize];
        if copy_from_user(self.proc(cur).space.as_ref().unwrap(), ptr, text).is_err() {
            return BAD_ADDRESS;
        }
        // Printable text, new lines, backspace and clear screen only: no
        // escape codes that could take over a terminal on the serial port.
        for byte in text.iter_mut() {
            if !matches!(*byte, 0x20..0x7F | b'\n' | b'\r' | 0x08 | 0x0C) {
                *byte = b'?';
            }
        }
        // SAFETY: every byte is ASCII now.
        crate::kprint!("{}", unsafe { core::str::from_utf8_unchecked(text) });
        len as i64
    }

    /// Writes a table of all programs and what they are doing to `buffer`.
    fn sys_processes(&mut self, cur: usize, slot: u64, buffer: u64, capacity: u64) -> i64 {
        if self.cap(cur, slot) != Some(Capability::SystemInfo) {
            audit(
                self.proc(cur).name,
                "process list refused: it holds no SystemInfo capability in that slot",
            );
            return NO_CAPABILITY;
        }
        let mut report = Report {
            bytes: [0; REPORT_MAX],
            len: 0,
        };
        for (pid, p) in self.procs.iter().enumerate() {
            let Some(p) = p else { continue };
            let held = p.caps.iter().flatten().count();
            let doing = match p.state {
                State::Ready if pid == cur => "running (this is you)",
                State::Ready => "ready to run",
                State::Receiving { .. } => "waiting for messages",
                State::Calling { .. } | State::AwaitingReply { .. } => "waiting for a reply",
                State::Reading { .. } => "waiting for keys",
                State::Exited(0) => "finished",
                State::Exited(_) => "finished with an error",
                State::Killed => "stopped after a crash",
                State::TimedOut => "stopped at its time limit",
            };
            let _ = writeln!(report, "  {pid}  {:<10} {held} caps  {doing}", p.name);
        }
        let n = report.len.min(capacity as usize);
        match copy_to_user(
            self.proc(cur).space.as_ref().unwrap(),
            buffer,
            &report.bytes[..n],
        ) {
            Ok(()) => n as i64,
            Err(()) => BAD_ADDRESS,
        }
    }

    fn sys_revoke(&mut self, cur: usize, slot: u64) -> i64 {
        if self.cap(cur, slot).is_none() {
            audit(
                self.proc(cur).name,
                "revoke refused: it holds no capability in that slot",
            );
            return NO_CAPABILITY;
        }
        let removed = self.revoke_lent(cur, slot as usize);
        kprintln!(
            "[kernel] {} took back {removed} lent capability(s)",
            self.proc(cur).name
        );
        removed as i64
    }
}

/// Copies from a program's memory, checking every page belongs to it.
/// The kernel reads through its own direct map, so SMAP stays on.
/// Text built up in kernel memory before it is copied to a program.
struct Report {
    bytes: [u8; REPORT_MAX],
    len: usize,
}

impl core::fmt::Write for Report {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let n = s.len().min(REPORT_MAX - self.len);
        self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

fn copy_from_user(space: &AddressSpace, ptr: u64, out: &mut [u8]) -> Result<(), ()> {
    walk_user(space, ptr, out.len(), false, |phys, offset, n| {
        // SAFETY: `phys` is a user page we just checked, seen through the direct map.
        unsafe {
            core::ptr::copy_nonoverlapping(phys_to_virt::<u8>(phys), out[offset..].as_mut_ptr(), n)
        };
    })
}

/// Copies into a program's memory, checking every page is writable by it.
fn copy_to_user(space: &AddressSpace, ptr: u64, data: &[u8]) -> Result<(), ()> {
    walk_user(space, ptr, data.len(), true, |phys, offset, n| {
        // SAFETY: as above.
        unsafe {
            core::ptr::copy_nonoverlapping(data[offset..].as_ptr(), phys_to_virt::<u8>(phys), n)
        };
    })
}

fn walk_user(
    space: &AddressSpace,
    ptr: u64,
    len: usize,
    write: bool,
    mut each: impl FnMut(u64, usize, usize),
) -> Result<(), ()> {
    let end = ptr.checked_add(len as u64).ok_or(())?;
    if end > USER_TOP {
        return Err(());
    }
    // Check every page first, so a bad buffer changes nothing.
    let mut page = ptr & !(PAGE_SIZE - 1);
    while page < end {
        let (_, flags) = space.translate(page).ok_or(())?;
        if flags & USER == 0 || (write && flags & WRITABLE == 0) {
            return Err(());
        }
        page += PAGE_SIZE;
    }
    let mut done = 0;
    while done < len {
        let virt = ptr + done as u64;
        let n = (PAGE_SIZE - (virt % PAGE_SIZE)).min((len - done) as u64) as usize;
        let (phys, _) = space.translate(virt).ok_or(())?;
        each(phys, done, n);
        done += n;
    }
    Ok(())
}
