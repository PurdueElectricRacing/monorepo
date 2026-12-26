set(CMAKE_SYSTEM_NAME Linux)
set(CMAKE_SYSTEM_PROCESSOR aarch64)

find_program(CMAKE_CXX_COMPILER
    NAMES aarch64-unknown-linux-gnu-g++ aarch64-linux-gnu-g++
    REQUIRED
)
