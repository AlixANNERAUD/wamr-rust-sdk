/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

#ifndef WAMR_SDK_MATH_H
#define WAMR_SDK_MATH_H

#define NAN (__builtin_nanf(""))
#define isnan(value) __builtin_isnan(value)
#define signbit(value) __builtin_signbit(value)

#define atan wamr_sdk_atan
#define atan2 wamr_sdk_atan2
#define ceil wamr_sdk_ceil
#define ceilf wamr_sdk_ceilf
#define fabs wamr_sdk_fabs
#define fabsf wamr_sdk_fabsf
#define floor wamr_sdk_floor
#define floorf wamr_sdk_floorf
#define fmax wamr_sdk_fmax
#define fmaxf wamr_sdk_fmaxf
#define fmin wamr_sdk_fmin
#define fminf wamr_sdk_fminf
#define isnan_double wamr_sdk_isnan_double
#define isnan_float wamr_sdk_isnan_float
#define pow wamr_sdk_pow
#define rint wamr_sdk_rint
#define rintf wamr_sdk_rintf
#define scalbn wamr_sdk_scalbn
#define signbit_double wamr_sdk_signbit_double
#define signbit_float wamr_sdk_signbit_float
#define sqrt wamr_sdk_sqrt
#define sqrtf wamr_sdk_sqrtf
#define trunc wamr_sdk_trunc
#define truncf wamr_sdk_truncf

double ceil(double value);
float ceilf(float value);
double fabs(double value);
float fabsf(float value);
double floor(double value);
float floorf(float value);
double rint(double value);
float rintf(float value);
double sqrt(double value);
float sqrtf(float value);
double trunc(double value);
float truncf(float value);

#endif
