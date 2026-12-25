#include "wasm_export.h"
/* The public interface does not tell whether a memory declares a maximum. */
#include "wasm.h"
/* The import result helper writes into the suspended interpreter frame. */
#include "wasm_exec_env.h"
#include "wasm_interp.h"

#if defined(WAMR_REQUIRE_READ_ONLY_BINARY) && !WASM_ENABLE_READ_ONLY_BINARY
#error "Borrowed modules require a read-only interpreter"
#endif

/* allocation.rs aligns every allocation to this. It must cover max_align_t,
   which C99 does not declare, so check its two members. */
#define ALLOCATION_ALIGNMENT (sizeof(void *) == 8 ? 16 : 8)
_Static_assert(__alignof__(long long) <= ALLOCATION_ALIGNMENT
                   && __alignof__(long double) <= ALLOCATION_ALIGNMENT,
               "the allocator alignment is smaller than max_align_t");

extern void *wamr_sdk_allocate(bool linear, unsigned int size);
extern void *wamr_sdk_resize(bool linear, void *pointer, unsigned int size);
extern void wamr_sdk_free(void *pointer);

static void *
allocate(mem_alloc_usage_t usage, unsigned int size)
{
    return wamr_sdk_allocate(usage == Alloc_For_LinearMemory, size);
}

static void *
resize(mem_alloc_usage_t usage, bool mapped, void *pointer, unsigned int size)
{
    if (mapped)
        return NULL;
    return wamr_sdk_resize(usage == Alloc_For_LinearMemory, pointer, size);
}

static void
deallocate(mem_alloc_usage_t usage, void *pointer)
{
    (void)usage;
    wamr_sdk_free(pointer);
}

bool
wamr_sdk_initialize(void)
{
    RuntimeInitArgs options = { 0 };
    options.mem_alloc_type = Alloc_With_Allocator;
    options.mem_alloc_option.allocator.malloc_func = allocate;
    options.mem_alloc_option.allocator.realloc_func = resize;
    options.mem_alloc_option.allocator.free_func = deallocate;
    return wasm_runtime_full_init(&options);
}

/* The results match the `IMPORTS_` constants of the Rust bindings. */
uint32_t
wamr_sdk_check_imports(wasm_module_t module)
{
    int32_t count = wasm_runtime_get_import_count(module);
    if (count < 0)
        return 1;
    for (int32_t index = 0; index < count; ++index) {
        wasm_import_t import = { 0 };
        wasm_runtime_get_import_type(module, index, &import);
        if (import.kind != WASM_IMPORT_EXPORT_KIND_FUNC)
            return 2;
        /* A native signature matches only the first result. Refuse an
           import with more than one result here. Current WAMR also traps at the call. Older WAMR
           drops three result cells or more, which corrupts the guest stack,
           so this check stays. */
        if (!import.linked
            || wasm_func_type_get_result_count(import.u.func_type) > 1)
            return 1;
    }
    return 0;
}

/* The memory helpers read only memories[0]. Memory imports are rejected at
   load (UnsupportedImport), and the profile disables multi-memory, so the
   loader refuses a second memory. */
bool
wamr_sdk_memory_has_maximum(wasm_module_t module)
{
    const WASMModule *bytecode = (const WASMModule *)module;
    return bytecode->memory_count == 0
           || (bytecode->memories[0].flags & MAX_PAGE_COUNT_FLAG) != 0;
}

/* The loader merges the pages of a memory that cannot grow into one page,
 * so compare sizes in bytes. A memory without a custom page size declared
 * 64 KiB pages. */
uint64_t
wamr_sdk_memory_initial_bytes(wasm_module_t module)
{
    const WASMModule *bytecode = (const WASMModule *)module;
    if (bytecode->memory_count == 0)
        return 0;
    const WASMMemory *memory = &bytecode->memories[0];
    return (uint64_t)memory->num_bytes_per_page * memory->init_page_count;
}

uint32_t
wamr_sdk_memory_declared_page_bytes(wasm_module_t module)
{
    const WASMModule *bytecode = (const WASMModule *)module;
    if (bytecode->memory_count == 0)
        return DEFAULT_NUM_BYTES_PER_PAGE;
    const WASMMemory *memory = &bytecode->memories[0];
    return (memory->flags & CUSTOM_PAGE_SIZE_FLAG) != 0
               ? memory->num_bytes_per_page
               : DEFAULT_NUM_BYTES_PER_PAGE;
}

wasm_module_inst_t
wamr_sdk_instantiate(wasm_module_t module, void *data, uint32_t stack_size,
                     uint32_t maximum_pages, char *error, uint32_t error_size)
{
    struct InstantiationArgs2 *options;
    if (!wasm_runtime_instantiation_args_create(&options))
        return NULL;
    wasm_runtime_instantiation_args_set_custom_data(options, data);
    wasm_runtime_instantiation_args_set_default_stack_size(options, stack_size);
    wasm_runtime_instantiation_args_set_max_memory_pages(options, maximum_pages);
    wasm_runtime_instantiation_args_set_host_managed_heap_size(options, 0);
    wasm_module_inst_t instance =
        wasm_runtime_instantiate_ex2(module, options, error, error_size);
    wasm_runtime_instantiation_args_destroy(options);
    return instance;
}

wasm_function_inst_t
wamr_sdk_find_command(wasm_module_inst_t instance, const char *name)
{
    wasm_function_inst_t function = wasm_runtime_lookup_function(instance, name);
    if (function && !wasm_func_get_param_count(function, instance)
        && !wasm_func_get_result_count(function, instance))
        return function;
    return NULL;
}

uint8_t *
wamr_sdk_memory(wasm_module_inst_t instance, uint64_t *size)
{
    wasm_memory_inst_t memory = wasm_runtime_get_default_memory(instance);
    if (!memory)
        return NULL;
    *size = (uint64_t)wasm_memory_get_cur_page_count(memory)
            * wasm_memory_get_bytes_per_page(memory);
    return wasm_memory_get_base_address(memory);
}

/* Replaces the 32-bit result of the import that suspended the call.
 *
 * An import that calls `Caller::suspend` sets the instruction limit to 0. The
 * interpreter writes the import result to the caller frame, then suspends
 * before the next instruction, with that frame as the suspended frame. The
 * classic interpreter keeps the result on top of the operand stack. The fast
 * interpreter keeps it in the slot that the call instruction named. Returns
 * false when no call is suspended. */
bool
wamr_sdk_set_import_result(wasm_exec_env_t exec_env, uint32_t value)
{
    WASMInterpFrame *frame = exec_env->metering_suspend_frame;
    if (!frame)
        return false;
#if WASM_ENABLE_FAST_INTERP != 0
    frame->lp[frame->ret_offset] = value;
#else
    frame->sp[-1] = value;
#endif
    return true;
}
