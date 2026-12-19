//! Match the editor's per-thread floating-point mode without leaking it to callers.

pub(crate) struct FloatingPointScope {
    #[cfg(target_arch = "x86_64")]
    previous: u32,
}

impl FloatingPointScope {
    pub(crate) fn initialize_worker() {
        #[cfg(target_arch = "x86_64")]
        write(read() | 0x8040);
    }

    pub(crate) fn new() -> Self {
        #[cfg(target_arch = "x86_64")]
        {
            let previous = read();
            write(previous | 0x8040);
            Self { previous }
        }
        #[cfg(not(target_arch = "x86_64"))]
        Self {}
    }
}

impl Drop for FloatingPointScope {
    fn drop(&mut self) {
        #[cfg(target_arch = "x86_64")]
        write(self.previous);
    }
}

#[cfg(target_arch = "x86_64")]
fn read() -> u32 {
    let mut value = 0_u32;
    // MXCSR is thread local; the instruction writes exactly one aligned u32.
    unsafe {
        std::arch::asm!("stmxcsr [{address}]", address = in(reg) &mut value,
            options(nostack, preserves_flags));
    }
    value
}

#[cfg(target_arch = "x86_64")]
fn write(value: u32) {
    // Only valid bits from the current register and the native FTZ/DAZ mask are used.
    unsafe {
        std::arch::asm!("ldmxcsr [{address}]", address = in(reg) &value,
            options(nostack, preserves_flags));
    }
}
