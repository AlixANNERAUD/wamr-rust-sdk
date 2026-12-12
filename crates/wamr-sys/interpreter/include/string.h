/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

#ifndef WAMR_SDK_STRING_H
#define WAMR_SDK_STRING_H

#include <stddef.h>

/* The firmware provides these functions. */
int strcmp(const char *left, const char *right);
char *strtok_r(char *text, const char *delimiters, char **next);
void *memcpy(void *restrict destination, const void *restrict source, size_t size);
void *memmove(void *destination, const void *source, size_t size);
void *memset(void *destination, int value, size_t size);
int memcmp(const void *left, const void *right, size_t size);
size_t strlen(const char *text);

#endif
