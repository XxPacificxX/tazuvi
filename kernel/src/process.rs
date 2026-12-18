//! Processes, capabilities and message passing.
//!
//! Every program runs in its own address space and can only act through
//! capabilities: unforgeable permissions the kernel handed it at start-up,
//! kept in numbered slots that only the kernel can change. A program names a
//! slot when it asks for something; an empty slot, or a capability without
//! the right permission, is refused and written to the audit log.
//!
//! Programs talk only by synchronous messages through endpoints: a client
//! `call`s an endpoint and waits, a service `recv`s on it, then `reply`s.
//! The kernel copies each message between the two address spaces, so no
//! program ever sees another's memory.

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

const USER_STACK_TOP: u64 = 0x0000_7FFF_FFFF_0000;
const USER_STACK_PAGES: u64 = 16; // 64 KiB

// System call numbers.
const SYS_EXIT: u64 = 0;
const SYS_LOG: u64 = 1;
const SYS_CALL: u64 = 2;
const SYS_RECV: u64 = 3;
const SYS_REPLY: u64 = 4;
const SYS_YIELD: u64 = 5;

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// May write to the system log.
    Log,
    /// May use message endpoint `id` with the given rights.
    Endpoint { id: u8, rights: u8 },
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
        reply: u64,
        capacity: u64,
    },
    /// Message delivered; waiting for the service's reply.
    AwaitingReply {
        server: usize,
        reply: u64,
        capacity: u64,
    },
    Exited(i64),
    Killed,
}

pub struct Process {
    pub name: &'static str,
    space: Option<AddressSpace>,
    context: TrapFrame,
    pub state: State,
    caps: [Option<Capability>; SLOTS],
    /// The client this process must answer next (set by `recv`).
    reply_to: Option<usize>,
    message: [u8; MAX_MESSAGE],
    message_len: usize,
}

struct Table {
    procs: [Option<Process>; MAX_PROCESSES],
    current: usize,
}

static TABLE: SpinLock<Table> = SpinLock::new(Table {
    procs: [const { None }; MAX_PROCESSES],
    current: 0,
});

/// Requests that were refused, for the audit log and the self-tests.
pub static DENIALS: AtomicU64 = AtomicU64::new(0);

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
        caps[slot] = Some(cap);
    }
    let context = TrapFrame {
        rip: entry,
        cs: USER_CODE as u64,
        rflags: 0x2, // interrupts stay off until the timer driver lands
        rsp: USER_STACK_TOP,
        ss: USER_DATA as u64,
        ..TrapFrame::default()
    };
    let mut t = TABLE.lock();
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
    });
    kprintln!(
        "[kernel] started {name} (process {pid}) with {} capabilities",
        grants.len()
    );
    Ok(pid)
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
    let (a, b, c, d, e) = (frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8);
    match frame.rax {
        SYS_EXIT => {
            let name = t.proc(cur).name;
            kprintln!("[kernel] {name} finished with code {}", a as i64);
            t.end(cur, State::Exited(a as i64));
            t.schedule(frame, false);
        }
        SYS_LOG => frame.rax = t.sys_log(cur, a, b, c) as u64,
        SYS_CALL => t.sys_call(frame, cur, a, b, c, d, e),
        SYS_RECV => t.sys_recv(frame, cur, a, b, c),
        SYS_REPLY => frame.rax = t.sys_reply(cur, a, b) as u64,
        SYS_YIELD => {
            frame.rax = 0;
            t.schedule(frame, true);
        }
        _ => {
            let name = t.proc(cur).name;
            audit(name, "made an unknown system call");
            frame.rax = UNKNOWN_CALL as u64;
        }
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

    /// Saves the current program (if `save`), then loads the next ready one
    /// into `frame`. When nothing is ready, user programs are done.
    fn schedule(&mut self, frame: &mut TrapFrame, save: bool) {
        if save {
            let cur = self.current;
            self.proc(cur).context = frame.clone();
        }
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
            frame.rflags = (frame.rflags & 0xCD5) | 0x2;
            frame.cs = USER_CODE as u64;
            frame.ss = USER_DATA as u64;
            // SAFETY: a process's tables map the shared kernel half.
            unsafe { p.space.as_ref().unwrap().activate() };
            self.current = pid;
            return;
        }
        let idle = self
            .procs
            .iter()
            .flatten()
            .filter(|p| matches!(p.state, State::Receiving { .. }))
            .count();
        kprintln!("[kernel] All programs are done. {idle} service(s) idle, waiting for requests.");
        let mut summary: [(&'static str, Option<State>); MAX_PROCESSES] =
            [("", None); MAX_PROCESSES];
        for (slot, p) in summary.iter_mut().zip(self.procs.iter()) {
            *slot = p.as_ref().map_or(("", None), |p| (p.name, Some(p.state)));
        }
        crate::after_programs(&summary);
    }

    /// Ends a process, frees its memory and wakes anyone waiting on it.
    fn end(&mut self, pid: usize, state: State) {
        let p = self.proc(pid);
        p.state = state;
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

    /// Looks up an endpoint capability, auditing refusals.
    fn endpoint(&mut self, pid: usize, slot: u64, right: u8) -> Result<u8, i64> {
        let p = self.proc(pid);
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
        match p.caps.get(slot as usize).copied().flatten() {
            Some(Capability::Endpoint { id, rights }) if rights & right != 0 => Ok(id),
            Some(Capability::Endpoint { .. }) => {
                audit(p.name, no_right);
                Err(NOT_PERMITTED)
            }
            _ => {
                audit(p.name, no_cap);
                Err(NO_CAPABILITY)
            }
        }
    }

    fn sys_log(&mut self, pid: usize, slot: u64, ptr: u64, len: u64) -> i64 {
        let p = self.proc(pid);
        if p.caps.get(slot as usize).copied().flatten() != Some(Capability::Log) {
            audit(
                p.name,
                "log refused: it holds no Log capability in that slot",
            );
            return NO_CAPABILITY;
        }
        if len as usize > MAX_MESSAGE {
            return TOO_LONG;
        }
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

    #[allow(clippy::too_many_arguments)]
    fn sys_call(
        &mut self,
        frame: &mut TrapFrame,
        cur: usize,
        slot: u64,
        ptr: u64,
        len: u64,
        reply: u64,
        cap: u64,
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
            let n = (len).min(capacity) as usize;
            let delivered = copy_to_user(s.space.as_ref().unwrap(), buffer, &message[..n]).is_ok();
            s.context.rax = if delivered {
                n as u64
            } else {
                BAD_ADDRESS as u64
            };
            s.state = State::Ready;
            s.reply_to = delivered.then_some(cur);
            self.proc(cur).state = State::AwaitingReply {
                server,
                reply,
                capacity: cap,
            };
        } else {
            self.proc(cur).state = State::Calling {
                endpoint,
                reply,
                capacity: cap,
            };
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
            let State::Calling {
                reply,
                capacity: reply_cap,
                ..
            } = c.state
            else {
                unreachable!()
            };
            let mut message = [0u8; MAX_MESSAGE];
            let n = c.message_len.min(capacity as usize);
            message[..n].copy_from_slice(&c.message[..n]);
            c.state = State::AwaitingReply {
                server: cur,
                reply,
                capacity: reply_cap,
            };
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

    fn sys_reply(&mut self, cur: usize, ptr: u64, len: u64) -> i64 {
        let Some(client) = self.proc(cur).reply_to.take() else {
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
        let Some(c) = self.procs[client].as_mut() else {
            return PEER_DIED;
        };
        let State::AwaitingReply {
            server,
            reply,
            capacity,
        } = c.state
        else {
            return PEER_DIED;
        };
        if server != cur {
            return NOT_IN_CALL;
        }
        let n = (len.min(capacity)) as usize;
        let ok = copy_to_user(c.space.as_ref().unwrap(), reply, &message[..n]).is_ok();
        c.context.rax = if ok { n as u64 } else { BAD_ADDRESS as u64 };
        c.state = State::Ready;
        0
    }
}

/// Copies from a program's memory, checking every page belongs to it.
/// The kernel reads through its own direct map, so SMAP stays on.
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
