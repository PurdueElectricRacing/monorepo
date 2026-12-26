#include <chrono>
#include <iostream>
#include <thread>

int count = 0;

int main() {
    while (true) {
        std::cout << "hello world " << count++ << std::endl;
        std::this_thread::sleep_for(std::chrono::seconds(1));
    }

    return 0;
}
