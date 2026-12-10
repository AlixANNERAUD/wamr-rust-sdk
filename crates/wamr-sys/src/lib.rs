/*
 * Copyright (C) 2023 Liquid Reply GmbH. All rights reserved.
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

// Suppress the flurry of warnings caused by using "C" naming conventions
#![allow(non_upper_case_globals)]
#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(all(feature = "interpreter", feature = "fast_interpreter"))]
compile_error!("the classic and fast interpreter features are mutually exclusive");

#[cfg(any(feature = "interpreter", feature = "fast_interpreter"))]
pub mod interpreter;

// This matches bindgen::Builder output.
#[cfg(not(any(feature = "interpreter", feature = "fast_interpreter")))]
include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
