/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

/* Host test of the private C library. The private headers rename each
 * function, so these calls do not reach the C library of the host. */

#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The test reports a failure with the line number as the exit status of the
 * process. Line numbers above 255 are reported as 255. */
void exit(int status) __attribute__((noreturn));
#define CHECK(condition) \
    ((condition) ? (void)0 : fail(__LINE__, #condition))

int puts(const char *text);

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

/* Format into a buffer of 64 bytes and compare the result and the length. */
static void
expect(int line, const char *expected, const char *format, ...)
{
    char buffer[64];
    memset(buffer, '#', sizeof(buffer));
    va_list arguments;
    va_start(arguments, format);
    int length = vsnprintf(buffer, sizeof(buffer), format, arguments);
    va_end(arguments);
    if (length != (int)strlen(expected) || strcmp(buffer, expected) != 0) {
        puts(buffer);
        fail(line, expected);
    }
}
#define EXPECT(expected, ...) expect(__LINE__, expected, __VA_ARGS__)

/* An unsupported format returns -1 and leaves a terminated string. */
static void
reject(int line, const char *format, ...)
{
    char buffer[64];
    memset(buffer, '#', sizeof(buffer));
    va_list arguments;
    va_start(arguments, format);
    int length = vsnprintf(buffer, sizeof(buffer), format, arguments);
    va_end(arguments);
    if (length != -1 || strcmp(buffer, "a") != 0)
        fail(line, format);
}
#define REJECT(...) reject(__LINE__, __VA_ARGS__)

static void
test_formats(void)
{
    EXPECT("", "");
    EXPECT("text 100%", "text 100%%");
    EXPECT("a word", "%c %s", 'a', "word");
    EXPECT("[(null)]", "[%s]", (const char *)NULL);
    EXPECT("-12 34 0", "%d %i %u", -12, 34, 0u);
    EXPECT("beef BEEF", "%x %X", 0xbeefu, 0xbeefu);
    EXPECT("0x1234", "%p", (void *)(uintptr_t)0x1234);
    EXPECT("   42|00042|-0042|  -42", "%5d|%05d|%05d|%5d", 42, 42, -42, -42);
    EXPECT("0000beef", "%08x", 0xbeefu);
    EXPECT("-2147483648 4294967295", "%d %u", INT_MIN, UINT_MAX);
    EXPECT("-5 5 5", "%ld %lu %lx", -5L, 5UL, 5UL);
    EXPECT("-9223372036854775808", "%lld", LLONG_MIN);
    EXPECT("18446744073709551615", "%llu", ULLONG_MAX);
    EXPECT("ffffffffffffffff", "%llx", ULLONG_MAX);
    EXPECT("7 -7", "%zu %zd", (size_t)7, (ptrdiff_t)-7);

    REJECT("a%f", 1.0);
    REJECT("a%.2d", 1);
    REJECT("a%-5d", 1);
    REJECT("a%5s", "b");
    REJECT("a%33d", 1);
    REJECT("a%lp", (void *)NULL);
    REJECT("a%");
}

static void
test_truncation(void)
{
    char buffer[8];
    memset(buffer, '#', sizeof(buffer));
    CHECK(snprintf(buffer, 4, "%s", "abcdef") == 6);
    CHECK(memcmp(buffer, "abc\0####", sizeof(buffer)) == 0);

    CHECK(snprintf(buffer, 1, "%d", 1234) == 4);
    CHECK(buffer[0] == '\0' && buffer[1] == 'b');

    memset(buffer, '#', sizeof(buffer));
    CHECK(snprintf(buffer, 0, "%d", 1234) == 4);
    CHECK(buffer[0] == '#');
    CHECK(snprintf(NULL, 0, "%s and %05d", "size", 7) == 14);
}

static int
compare_integers(const void *left, const void *right)
{
    int first = *(const int *)left;
    int second = *(const int *)right;
    return (first > second) - (first < second);
}

struct entry {
    const char *name;
    int value;
};

static int
compare_entries(const void *left, const void *right)
{
    return strcmp(((const struct entry *)left)->name,
                  ((const struct entry *)right)->name);
}

static void
test_sort_and_search(void)
{
    enum { capacity = 33 };
    for (int count = 0; count <= capacity; count++) {
        int values[capacity + 1];
        int sum = 0;
        for (int index = 0; index < count; index++) {
            /* A permutation with duplicate values. */
            values[index] = (index * 17 + 5) % 23;
            sum += values[index];
        }
        values[count] = -1;
        qsort(values, (size_t)count, sizeof(values[0]), compare_integers);
        for (int index = 0; index < count; index++) {
            CHECK(index == 0 || values[index - 1] <= values[index]);
            sum -= values[index];
        }
        CHECK(sum == 0);
        CHECK(values[count] == -1);
        for (int key = -1; key <= 23; key++) {
            int present = 0;
            for (int index = 0; index < count; index++)
                present |= values[index] == key;
            const int *found = bsearch(&key, values, (size_t)count,
                                       sizeof(values[0]), compare_integers);
            CHECK(present ? found && *found == key : !found);
        }
    }

    struct entry entries[] = { { "gamma", 3 }, { "alpha", 1 }, { "beta", 2 } };
    qsort(entries, 3, sizeof(entries[0]), compare_entries);
    CHECK(entries[0].value == 1 && entries[1].value == 2
          && entries[2].value == 3);
    struct entry key = { "beta", 0 };
    CHECK(bsearch(&key, entries, 3, sizeof(entries[0]), compare_entries)
          == &entries[1]);
}

int
main(void)
{
    test_formats();
    test_truncation();
    test_sort_and_search();
    return 0;
}
