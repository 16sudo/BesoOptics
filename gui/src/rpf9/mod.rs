//! Minimal read-only RPF9 path vendored from vicerpf-core (MIT).
//! Only the pieces needed to open the user's local `data.rpf`, descend into
//! nested archives, and decode a resource entry are compiled in.

// The vendored subset keeps upstream module seams (texture tiling, PS5/ELF scanners,
// encoding helpers) that this read-only path never calls; silencing dead_code keeps
// the port byte-faithful to upstream instead of pruning it into a fork.
#![allow(dead_code)]

pub mod crypto;
pub mod exe;
pub mod hash;
pub mod platform;
pub mod rpf;
