/**
 * @file can.hpp
 * @brief Linux CAN interface wrapper
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#pragma once

#include <linux/can.h>
#include <linux/can/raw.h>
#include <net/if.h>
#include <sys/socket.h>
#include <unistd.h>

inline int open_can(const char *ifname) {
    const auto ifindex = if_nametoindex(ifname);
    if (ifindex == 0) {
        return -1; // not found
    }

    const int fd = socket(AF_CAN, SOCK_RAW | SOCK_NONBLOCK, CAN_RAW);
    if (fd < 0) {
        return -1; // failed to create socket
    }

    sockaddr_can address = {
        .can_family = AF_CAN,
        .can_ifindex = (int)ifindex,
    };

    if (bind(fd, (const sockaddr *)&address, sizeof(address)) < 0) {
        close(fd);
        return -1; // failed to bind socket
    }

    return fd;
}


