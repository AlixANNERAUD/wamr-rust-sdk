/*
 * Copyright (C) 2019 Intel Corporation. All rights reserved.
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

#![cfg_attr(any(feature = "interpreter", feature = "fast_interpreter"), no_std)]
#![cfg_attr(
    feature = "interpreter",
    doc = "An allocator-backed classic WebAssembly interpreter."
)]
#![cfg_attr(
    feature = "fast_interpreter",
    doc = "An allocator-backed fast WebAssembly interpreter."
)]

#![cfg_attr(
    not(any(feature = "interpreter", feature = "fast_interpreter")),
    doc = include_str!("standard.md")
)]

#[cfg(all(feature = "interpreter", feature = "fast_interpreter"))]
compile_error!("the classic and fast interpreter features are mutually exclusive");

#[cfg(any(feature = "interpreter", feature = "fast_interpreter"))]
extern crate alloc;

#[cfg(any(feature = "interpreter", feature = "fast_interpreter"))]
pub mod interpreter;

#[cfg(not(any(feature = "interpreter", feature = "fast_interpreter")))]
mod standard;
#[cfg(not(any(feature = "interpreter", feature = "fast_interpreter")))]
pub use standard::*;

pub use wamr_sys as sys;
