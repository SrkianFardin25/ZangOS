//! The types the generic kernel sees: the register frame it saves and the
//! system-call numbers with the registers their arguments arrive in.
//! Mirrors Linux arch/x86/include/.

pub mod abi;
pub mod context;
