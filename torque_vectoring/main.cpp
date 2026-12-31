#include "can.hpp"

#include <chrono>
#include <cstring>
#include <iostream>
#include <thread>

int count = 0;

inline bool send_count(int fd, canid_t id, int count) {
    can_frame frame = {
        .can_id = id,
        .can_dlc = sizeof(count),
        .data = {},
    };

    std::memcpy(frame.data, &count, sizeof(int));

    return write(fd, &frame, sizeof(frame)) == CAN_MTU;
}


int main() {
    int vcan_fd = open_can("vcan");
    int mcan_fd = open_can("mcan");
    int scan_fd = open_can("scan");

    while (true) {
        std::cout << "hello world " << count << std::endl;
        std::this_thread::sleep_for(std::chrono::seconds(1));

        if (!send_count(vcan_fd, 0x1, count)) {
            std::cout << "fail on vcan" << std::endl;
        }
        if (!send_count(mcan_fd, 0x2, count)) {
            std::cout << "fail on mcan" << std::endl;
        }
        if (!send_count(scan_fd, 0x3, count)) {
            std::cout << "fail on scan" << std::endl;
        }

        count++;
    }

    return 0;
}
