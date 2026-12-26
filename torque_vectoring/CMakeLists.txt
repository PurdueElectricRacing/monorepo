cmake_minimum_required(VERSION 3.20)
project(torque_vectoring LANGUAGES CXX)

set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_executable(torque-vectoring main.cpp)
target_compile_features(torque-vectoring PRIVATE cxx_std_20)
set_target_properties(torque-vectoring PROPERTIES
    CXX_EXTENSIONS OFF
    OUTPUT_NAME app
)

if(CMAKE_CROSSCOMPILING AND CMAKE_SYSTEM_NAME STREQUAL "Linux"
    AND CMAKE_SYSTEM_PROCESSOR STREQUAL "aarch64")
    target_compile_options(torque-vectoring PRIVATE -O2)
    target_link_options(torque-vectoring PRIVATE -static)
endif()
