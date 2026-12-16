# Cross builds name the Rust target in CARGO_TARGET, as a CMake variable
# (-DCARGO_TARGET=...) or in the environment, the same as setup.py.
if(NOT DEFINED CARGO_TARGET AND DEFINED ENV{CARGO_TARGET})
    set(CARGO_TARGET $ENV{CARGO_TARGET})
endif()

add_library(usermod_nodetree INTERFACE)

target_sources(usermod_nodetree INTERFACE
    ${CMAKE_CURRENT_LIST_DIR}/nodetree_mpy.c
)

target_include_directories(usermod_nodetree INTERFACE
    ${CMAKE_CURRENT_LIST_DIR}/../include
)

target_link_libraries(usermod_nodetree INTERFACE
    ${CMAKE_CURRENT_LIST_DIR}/../target/${CARGO_TARGET}/release/libnodetree.a
)

target_link_libraries(usermod INTERFACE usermod_nodetree)
