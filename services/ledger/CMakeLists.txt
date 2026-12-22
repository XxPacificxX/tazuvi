cmake_minimum_required(VERSION 3.20)
file(READ "${CMAKE_CURRENT_SOURCE_DIR}/../../VERSION" TAZUVI_VERSION)
string(STRIP "${TAZUVI_VERSION}" TAZUVI_VERSION)
project(tazuvi_ledger VERSION ${TAZUVI_VERSION} LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
if(NOT CMAKE_BUILD_TYPE)
  set(CMAKE_BUILD_TYPE Release)
endif()
add_compile_options(-Wall -Wextra -Wpedantic -Werror)
# Hardening: stack protector, fortified libc calls, full RELRO, PIE.
add_compile_options(-fstack-protector-strong -D_FORTIFY_SOURCE=2 -fPIE)
add_link_options(-Wl,-z,relro,-z,now -pie)

add_library(ledger STATIC src/proc_net.cpp src/ledger.cpp)
target_include_directories(ledger PUBLIC src)

add_executable(tazuvi-ledger src/main.cpp)
target_link_libraries(tazuvi-ledger PRIVATE ledger)
target_compile_definitions(tazuvi-ledger PRIVATE TAZUVI_VERSION="${TAZUVI_VERSION}")

enable_testing()
add_executable(ledger-tests tests/tests.cpp)
target_link_libraries(ledger-tests PRIVATE ledger)
add_test(NAME ledger-tests COMMAND ledger-tests)
