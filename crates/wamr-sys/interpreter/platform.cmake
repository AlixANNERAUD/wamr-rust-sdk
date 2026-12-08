include_directories(
  "${CMAKE_CURRENT_LIST_DIR}"
  "${SHARED_DIR}/platform/include")
include("${SHARED_DIR}/platform/common/libc-util/platform_common_libc_util.cmake")
set(PLATFORM_SHARED_SOURCE "${CMAKE_CURRENT_LIST_DIR}/platform.c"
  ${PLATFORM_COMMON_LIBC_UTIL_SOURCE} ${PLATFORM_COMMON_MATH_SOURCE})
