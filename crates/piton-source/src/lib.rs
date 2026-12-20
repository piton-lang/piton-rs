//! Shared source utilities: file walks that obey ignore rules, content
//! search, a syntax-aware symbol index, checked edits and managed
//! processes.
//!
//! Nothing here knows about Piton. A project without specifications uses
//! the same functions. The Piton tools and Piton Chat use them for code.

pub mod component;
pub mod edit;
pub mod grammars;
pub mod flow;
pub mod index;
pub mod process;
pub mod scip;
pub mod search;
pub mod walk;

/// A short fingerprint of a text: 16 hexadecimal digits. An edit uses it
/// to find a file that changed after a person or an agent read it.
pub fn revision(text: &[u8]) -> String {
    // FNV-1a over 128 bits, as two independent 64-bit lanes. It is fast and
    // stable. It must find changes, not resist attacks.
    let mut a: u64 = 0xcbf2_9ce4_8422_2325;
    let mut b: u64 = 0x8422_2325_cbf2_9ce4 ^ text.len() as u64;
    for byte in text {
        a = (a ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
        b = (b ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(5);
    }
    format!("{:08x}{:08x}", (a >> 32) as u32 ^ a as u32, (b >> 32) as u32 ^ b as u32)
}

/// True when the bytes look like a binary file: a NUL in the first 8 KiB.
pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|byte| *byte == 0)
}

/// A path relative to `root`, with forward slashes.
pub fn relative(root: &std::path::Path, path: &std::path::Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}
