/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

#ifndef WAMR_SDK_STDLIB_H
#define WAMR_SDK_STDLIB_H

#include <stddef.h>

#define abort wamr_sdk_abort
#define abs wamr_sdk_abs
#define bsearch wamr_sdk_bsearch
#define qsort wamr_sdk_qsort

typedef int (*wamr_sdk_compare)(const void *, const void *);

__attribute__((noreturn)) void abort(void);
int abs(int value);
void *bsearch(const void *key, const void *base, size_t count, size_t size,
              wamr_sdk_compare compare);
void qsort(void *base, size_t count, size_t size, wamr_sdk_compare compare);

#endif
