/*
 * Copyright (C) 2019 Intel Corporation. All rights reserved.
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

#![cfg_attr(feature = "interpreter", no_std)]
#![cfg_attr(feature = "interpreter", doc = "An allocator-backed classic WebAssembly interpreter.")]

#![cfg_attr(not(feature = "interpreter"), doc = include_str!("standard.md"))]

#[cfg(feature = "interpreter")]
extern crate alloc;

#[cfg(feature = "interpreter")]
#[path = "interpreter/allocation.rs"]
mod allocation;

#[cfg(not(feature = "interpreter"))]
mod standard;
#[cfg(not(feature = "interpreter"))]
pub use standard::*;

pub use wamr_sys as sys;
