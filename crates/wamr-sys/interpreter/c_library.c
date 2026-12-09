/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

#include <assert.h>
#include <limits.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void
abort(void)
{
    wamr_sdk_panic("abort", __FILE__, __LINE__);
}

int
abs(int value)
{
    return value < 0 ? -value : value;
}

int
strcmp(const char *left, const char *right)
{
    while (*left && *left == *right) {
        left++;
        right++;
    }
    return (unsigned char)*left - (unsigned char)*right;
}

static bool
is_delimiter(char character, const char *delimiters)
{
    while (*delimiters)
        if (character == *delimiters++)
            return true;
    return false;
}

char *
strtok_r(char *text, const char *delimiters, char **next)
{
    if (!text)
        text = *next;
    while (*text && is_delimiter(*text, delimiters))
        text++;
    char *start = text;
    while (*text && !is_delimiter(*text, delimiters))
        text++;
    if (text == start) {
        *next = text;
        return NULL;
    }
    if (*text)
        *text++ = '\0';
    *next = text;
    return start;
}

void *
bsearch(const void *key, const void *base, size_t count, size_t size,
        wamr_sdk_compare compare)
{
    const unsigned char *first = base;
    while (count != 0) {
        size_t middle = count / 2;
        const unsigned char *entry = first + middle * size;
        int order = compare(key, entry);
        if (order == 0)
            return (void *)entry;
        if (order < 0)
            count = middle;
        else {
            first = entry + size;
            count -= middle + 1;
        }
    }
    return NULL;
}

static void
swap(unsigned char *left, unsigned char *right, size_t size)
{
    for (size_t byte = 0; byte < size; byte++) {
        unsigned char value = left[byte];
        left[byte] = right[byte];
        right[byte] = value;
    }
}

static void
sift_down(unsigned char *base, size_t root, size_t count, size_t size,
          wamr_sdk_compare compare)
{
    while (root < count / 2) {
        size_t child = 2 * root + 1;
        if (child + 1 < count
            && compare(base + child * size, base + (child + 1) * size) < 0)
            child++;
        if (compare(base + root * size, base + child * size) >= 0)
            return;
        swap(base + root * size, base + child * size, size);
        root = child;
    }
}

void
qsort(void *base, size_t count, size_t size, wamr_sdk_compare compare)
{
    /* Heapsort bounds both the stack use and the number of comparisons. */
    for (size_t parent = count / 2; parent != 0; parent--)
        sift_down(base, parent - 1, count, size, compare);
    while (count > 1) {
        count--;
        swap(base, (unsigned char *)base + count * size, size);
        sift_down(base, 0, count, size, compare);
    }
}

struct output {
    char *buffer;
    size_t capacity;
    size_t length;
};

static void
append(struct output *destination, char value)
{
    if (destination->length < destination->capacity)
        destination->buffer[destination->length] = value;
    destination->length++;
}

/* WAMR diagnostics use strings, characters, pointers and integers. The
 * integer formats allow a field width of at most 32 with space or zero padding.
 * Return -1 for an unsupported format. */
int
vsnprintf(char *buffer, size_t capacity, const char *format, va_list arguments)
{
    struct output destination = { buffer, capacity ? capacity - 1 : 0, 0 };
    bool valid = true;
    va_list values;
    va_copy(values, arguments);
    while (*format && destination.length <= INT_MAX) {
        if (*format != '%') {
            append(&destination, *format++);
            continue;
        }

        format++;
        char padding = *format == '0' ? '0' : ' ';
        unsigned int width = 0;
        while (*format >= '0' && *format <= '9') {
            width = width * 10 + (unsigned int)(*format++ - '0');
            if (width > 32)
                goto invalid_format;
        }

        enum { ordinary, long_integer, long_long_integer, size_integer } length = ordinary;
        if (*format == 'l') {
            format++;
            length = long_integer;
            if (*format == 'l') {
                format++;
                length = long_long_integer;
            }
        }
        else if (*format == 'z') {
            format++;
            length = size_integer;
        }

        char conversion = *format++;
        if (conversion == 's' && length == ordinary && width == 0) {
            const char *text = va_arg(values, const char *);
            if (!text)
                text = "(null)";
            while (*text && destination.length <= INT_MAX)
                append(&destination, *text++);
            continue;
        }
        if (conversion == '%' && length == ordinary && width == 0) {
            append(&destination, '%');
            continue;
        }
        if (conversion == 'c' && length == ordinary && width == 0) {
            append(&destination, (char)va_arg(values, int));
            continue;
        }

        const char *alphabet = conversion == 'X' ? "0123456789ABCDEF" : "0123456789abcdef";
        unsigned int radix = 10;
        unsigned long long number;
        const char *prefix = "";
        switch (conversion) {
            case 'p':
                if (length != ordinary)
                    goto invalid_format;
                number = (uintptr_t)va_arg(values, void *);
                prefix = "0x";
                radix = 16;
                break;
            case 'd':
            case 'i': {
                long long signed_number;
                switch (length) {
                    case long_long_integer: signed_number = va_arg(values, long long); break;
                    case long_integer: signed_number = va_arg(values, long); break;
                    case size_integer: signed_number = va_arg(values, ptrdiff_t); break;
                    default: signed_number = va_arg(values, int); break;
                }
                number = (unsigned long long)signed_number;
                if (signed_number < 0) {
                    prefix = "-";
                    number = 0 - number;
                }
                break;
            }
            case 'x':
            case 'X':
                radix = 16;
                /* Fall through. */
            case 'u':
                switch (length) {
                    case long_long_integer: number = va_arg(values, unsigned long long); break;
                    case long_integer: number = va_arg(values, unsigned long); break;
                    case size_integer: number = va_arg(values, size_t); break;
                    default: number = va_arg(values, unsigned int); break;
                }
                break;
            default:
                goto invalid_format;
        }

        char digits[20];
        unsigned int count = 0;
        do {
            digits[count++] = alphabet[number % radix];
            number /= radix;
        } while (number != 0);

        size_t field_size = count + strlen(prefix);
        if (padding == ' ')
            while (field_size < width) {
                append(&destination, ' ');
                field_size++;
            }
        while (*prefix)
            append(&destination, *prefix++);
        while (field_size < width) {
            append(&destination, '0');
            field_size++;
        }
        while (count != 0)
            append(&destination, digits[--count]);
    }
    goto finish;

invalid_format:
    valid = false;
finish:
    va_end(values);
    if (capacity)
        buffer[destination.length < capacity ? destination.length : capacity - 1] = '\0';
    return valid && destination.length <= INT_MAX ? (int)destination.length : -1;
}

int
snprintf(char *buffer, size_t capacity, const char *format, ...)
{
    va_list arguments;
    va_start(arguments, format);
    int length = vsnprintf(buffer, capacity, format, arguments);
    va_end(arguments);
    return length;
}
