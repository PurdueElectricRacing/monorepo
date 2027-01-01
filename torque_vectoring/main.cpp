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

void receive_CAN(std::optional<int> fd, const char *name) {
    if (!fd) {
        return;
    }

    can_frame frame{};
    if (read(*fd, &frame, sizeof(frame)) != CAN_MTU) {
        return;
    }

    std::cout << name << " RX 0x" << std::hex << frame.can_id << " [";
    for (int i = 0; i < frame.can_dlc; ++i) {
        std::cout << " 0x" << static_cast<int>(frame.data[i]);
    }
    std::cout << " ]" << std::dec << std::endl;
}

void receive_UART(std::optional<int> fd, const char *name) {
    if (!fd) {
        return;
    }

    char bytes[256];
    const auto received = read(*fd, bytes, sizeof(bytes));
    if (received <= 0) {
        return;
    }

    std::cout << name << " RX " << received << " bytes" << std::endl;
}

int main() {
    const auto vcan_fd = open_can("vcan");
    const auto mcan_fd = open_can("mcan");
    const auto scan_fd = open_can("scan");

    const auto rover_fd = open_serial("/dev/ttyGPSR", B115200);
    const auto base_fd = open_serial("/dev/ttyGPSB", B115200);

    while (true) {
        std::cout << "hello world " << g_count << std::endl;
        for (int tick = 0; tick < 10; ++tick) {
            receive_CAN(vcan_fd, "vcan");
            receive_CAN(mcan_fd, "mcan");
            receive_CAN(scan_fd, "scan");
            receive_UART(rover_fd, "GPS_R");
            receive_UART(base_fd, "GPS_B");
            std::this_thread::sleep_for(std::chrono::milliseconds(100));
        }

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
