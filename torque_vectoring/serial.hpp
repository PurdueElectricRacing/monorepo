/**
 * @file serial.hpp
 * @brief Linux serial interface wrapper
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#pragma once

#include <fcntl.h>
#include <termios.h>
#include <unistd.h>

#include <optional>

inline std::optional<int> open_serial(const char *path, speed_t baud) {
    // todo RDONLY for the real thing
    const int fd = open(path, O_RDWR | O_NOCTTY | O_NONBLOCK);
    if (fd < 0) {
        return std::nullopt;
    }

    termios config = {};
    if (tcgetattr(fd, &config) < 0) {
        close(fd);
        return std::nullopt;
    }

    cfmakeraw(&config);
    config.c_cflag |= CLOCAL | CREAD;
    config.c_cflag &= ~CRTSCTS;

    if (cfsetspeed(&config, baud) < 0 || tcsetattr(fd, TCSANOW, &config) < 0) {
        close(fd);
        return std::nullopt;
    }

    return fd;
}
