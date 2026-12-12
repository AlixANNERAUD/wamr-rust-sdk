/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

/* Host test of the host output function. It is built with the private C
 * library of the bare-metal profile, as on a board. The host function
 * receives a pointer and a length, and no variable argument list. */

#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

void exit(int status) __attribute__((noreturn));
int puts(const char *text);

int wamr_sdk_vprintf(const char *format, va_list arguments);

/* The test reports a failure with the line number as the exit status of the
 * process. Line numbers above 255 are reported as 255. */
#define CHECK(condition) \
    ((condition) ? (void)0 : fail(__LINE__, #condition))

static void
fail(int line, const char *condition)
{
    puts(condition);
    exit(line < 255 ? line : 255);
}

void
wamr_sdk_panic(const char *expression, const char *file, unsigned int line)
{
    (void)file;
    (void)line;
    fail(255, expression);
}

static char received[512];
static size_t received_length;
static unsigned int calls;

void
wamr_sdk_write(const char *text, size_t length)
{
    CHECK(length < sizeof(received));
    memcpy(received, text, length);
    received[length] = '\0';
    received_length = length;
    calls++;
}

static int
print(const char *format, ...)
{
    va_list arguments;
    va_start(arguments, format);
    int length = wamr_sdk_vprintf(format, arguments);
    va_end(arguments);
    return length;
}

int
main(void)
{
    /* The conversions of the WAMR messages. */
    print("#%02u: 0x%04x - %s\n", 3u, 0x2au, "inner");
    CHECK(calls == 1);
    CHECK(strcmp(received, "#03: 0x002a - inner\n") == 0);
    CHECK(received_length == strlen(received));

    print("%d %u %lu %lx %zd %zu %llu %p", -5, 7u, 123456ul, 0xabcul,
          (ptrdiff_t)-9, (size_t)10, 12345678901ull, (void *)0);
    CHECK(strcmp(received, "-5 7 123456 abc -9 10 12345678901 0x0") == 0);

    print("%" "u", (uint32_t)4000000000u);
    CHECK(strcmp(received, "4000000000") == 0);
    print("%012llX", 0xabcdefull);
    CHECK(strcmp(received, "000000ABCDEF") == 0);

    /* A text that is too long is truncated to 255 characters. */
    char text[400];
    memset(text, 'a', sizeof(text) - 1);
    text[sizeof(text) - 1] = '\0';
    print("%s", text);
    CHECK(received_length == 255);
    CHECK(received[254] == 'a' && received[255] == '\0');

    /* The host receives the text before a conversion that the library does
     * not support. */
    print("before %f after", 1.5);
    CHECK(strcmp(received, "before ") == 0);

    /* An empty text reaches the host as a zero length. */
    print("%s", "");
    CHECK(received_length == 0);
    return 0;
}
