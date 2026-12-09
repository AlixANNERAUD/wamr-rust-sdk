include_directories(
  "${CMAKE_CURRENT_LIST_DIR}"
  "${CMAKE_CURRENT_LIST_DIR}/include"
  "${SHARED_DIR}/platform/include"
  "${SHARED_DIR}/platform/common/libc-util")
include("${SHARED_DIR}/platform/common/math/platform_api_math.cmake")
# The upstream math source accesses floating-point words through integer pointers.
set_source_files_properties(${PLATFORM_COMMON_MATH_SOURCE}
  PROPERTIES COMPILE_OPTIONS -fno-strict-aliasing)
set(PLATFORM_SHARED_SOURCE
  "${CMAKE_CURRENT_LIST_DIR}/platform.c"
  "${CMAKE_CURRENT_LIST_DIR}/c_library.c"
  ${PLATFORM_COMMON_MATH_SOURCE})
