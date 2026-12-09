/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

#ifndef WAMR_SDK_ASSERT_H
#define WAMR_SDK_ASSERT_H

__attribute__((noreturn))
void wamr_sdk_panic(const char *expression, const char *file, unsigned int line);

#ifdef NDEBUG
#define assert(expression) ((void)0)
#else
#define assert(expression) \
    ((expression) ? (void)0 : wamr_sdk_panic(#expression, __FILE__, __LINE__))
#endif

#endif
