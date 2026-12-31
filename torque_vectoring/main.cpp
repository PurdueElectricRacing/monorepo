/**
 * @file main.cpp
 * @brief "Torque Vectoring" node source code
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#include <chrono>
#include <cstring>
#include <iostream>
#include <optional>
#include <thread>

#include "can.hpp"
#include "serial.hpp"

int g_count = 0;

inline bool send_CAN(std::optional<int> fd, canid_t id) {
    if (!fd) {
        return false;
    }

    can_frame frame = {
        .can_id = id,
        .can_dlc = sizeof(g_count),
        .data = {},
    };

    std::memcpy(frame.data, &g_count, sizeof(g_count));

    return write(*fd, &frame, sizeof(frame)) == CAN_MTU;
}

inline bool send_UART(std::optional<int> fd) {
    if (!fd) {
        return false;
    }

    return write(*fd, &g_count, sizeof(g_count)) == sizeof(g_count);
}


int main() {
    const auto vcan_fd = open_can("vcan");
    const auto mcan_fd = open_can("mcan");
    const auto scan_fd = open_can("scan");

    // todo rename to ttyGPSR and ttyGPSB
    const auto rover_fd = open_serial("/dev/ttyAMA0", B115200);
    const auto base_fd = open_serial("/dev/ttyAMA1", B115200);

    while (true) {
        std::cout << "hello world " << g_count << std::endl;
        std::this_thread::sleep_for(std::chrono::seconds(1));

        if (!send_CAN(vcan_fd, 0x1)) {
            std::cout << "fail on vcan" << std::endl;
        }
        if (!send_CAN(mcan_fd, 0x2)) {
            std::cout << "fail on mcan" << std::endl;
        }
        if (!send_CAN(scan_fd, 0x3)) {
            std::cout << "fail on scan" << std::endl;
        }
        if (!send_UART(rover_fd)) {
            std::cout << "fail on rover UART" << std::endl;
        }
        if (!send_UART(base_fd)) {
            std::cout << "fail on base UART" << std::endl;
        }

        g_count++;
    }

    return 0;
}
