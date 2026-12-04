/**
 * @file usb_device.c
 * @brief Periodic CAN<->USB forwarding
 *
 * @author Irving Wang (irvingw@purdue.edu)
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#include "usb_device.h"

#include <string.h>

#include "activity_leds.h"
#include "can_library/generated/SCAN.h"
#include "can_library/generated/VCAN.h"
#include "phal_G4/fdcan/fdcan.h"
#include "rtos/rtos.h"
#include "main.h"
#include "usb/usb_control.h"

#define NUM_CAN_BUSES 3U

static usb_rx_queue_t g_usb_rx_queues[NUM_CAN_BUSES] = {
    [0] = {.frames = {{0}}, .head = 0U, .tail = 0U, .count = 0U},
    [1] = {.frames = {{0}}, .head = 0U, .tail = 0U, .count = 0U},
    [2] = {.frames = {{0}}, .head = 0U, .tail = 0U, .count = 0U},
};

static bool bus_id_to_index(uint32_t bus_id, size_t* idx_out) {
    if (bus_id == VCAN_BUS_ID) {
        *idx_out = 0U;
        return true;
    }
    if (bus_id == g_fdcan2_bus_id) {
        *idx_out = 1U;
        return true;
    }
    if (bus_id == SCAN_BUS_ID) {
        *idx_out = 2U;
        return true;
    }
    return false;
}

void usb_rx_enqueue(const cannector_tx_frame_t* frames, size_t count) {
    uint32_t saved_primask = __get_PRIMASK();
    __disable_irq();
    for (size_t i = 0U; i < count; ++i) {
        size_t bus_idx = 0U;
        if (!bus_id_to_index(frames[i].bus_id, &bus_idx) || !is_valid_tx_frame(&frames[i])) {
            // Discard messages for inactive or unmapped buses
            continue;
        }

        usb_rx_queue_t* q = &g_usb_rx_queues[bus_idx];
        if (q->count == USB_RX_QUEUE_CAPACITY) {
            // Overwrite oldest frame on overflow
            q->head = (q->head + 1U) % USB_RX_QUEUE_CAPACITY;
            q->count--;
        }
        q->frames[q->tail] = frames[i];
        q->tail = (q->tail + 1U) % USB_RX_QUEUE_CAPACITY;
        q->count++;
    }
    __set_PRIMASK(saved_primask);
}

static bool usb_rx_peek(size_t bus_idx, cannector_tx_frame_t* frame, size_t* head_out) {
    bool has_frame = false;
    usb_rx_queue_t* q = &g_usb_rx_queues[bus_idx];

    uint32_t saved_primask = __get_PRIMASK();
    __disable_irq();
    if (q->count > 0U) {
        *frame = q->frames[q->head];
        *head_out = q->head;
        has_frame = true;
    }
    __set_PRIMASK(saved_primask);
    return has_frame;
}

static void usb_rx_pop(size_t bus_idx, size_t expected_head) {
    usb_rx_queue_t* q = &g_usb_rx_queues[bus_idx];

    uint32_t saved_primask = __get_PRIMASK();
    __disable_irq();
    if (q->count > 0U && q->head == expected_head) {
        q->head = (q->head + 1U) % USB_RX_QUEUE_CAPACITY;
        q->count--;
    }
    __set_PRIMASK(saved_primask);
}

// RX over USB -> CAN
static void process_usb_rx_frames(void) {
    static const struct {
        FDCAN_GlobalTypeDef* peripheral;
        activity_led_t led;
    } bus_map[NUM_CAN_BUSES] = {
        [0] = {FDCAN1, ACTIVITY_VCAN},
        [1] = {FDCAN2, ACTIVITY_MCAN},
        [2] = {FDCAN3, ACTIVITY_SCAN},
    };

    bool any_received = false;
    uint32_t now = xTaskGetTickCount();

    for (size_t bus_idx = 0U; bus_idx < NUM_CAN_BUSES; ++bus_idx) {
        cannector_tx_frame_t rx_frame = {0};
        size_t head = 0U;

        while (usb_rx_peek(bus_idx, &rx_frame, &head)) {
            bool is_extended = (rx_frame.is_extended_id != 0U);
            uint32_t max_can_id = is_extended ? PHAL_FDCAN_MAX_EXT_ID : PHAL_FDCAN_MAX_STD_ID;

            // Discard frames with invalid DLC or mismatching ID type
            if (rx_frame.dlc > 8U || rx_frame.can_id > max_can_id) {
                any_received = true;
                usb_rx_pop(bus_idx, head);
                continue;
            }

            CanMsgTypeDef_t msg = {0};
            msg.Bus = bus_map[bus_idx].peripheral;
            msg.IDE = is_extended;
            if (msg.IDE) {
                msg.ExtId = rx_frame.can_id;
            } else {
                msg.StdId = (uint16_t)rx_frame.can_id;
            }
            msg.DLC = rx_frame.dlc;
            memcpy(msg.Data, rx_frame.data, rx_frame.dlc);

            if (!PHAL_FDCAN_send(&msg)) {
                // Hardware TX FIFO is full for this bus; stop servicing this
                // queue for now so the remaining buses are not blocked
                break;
            }

            any_received = true;
            usb_rx_pop(bus_idx, head);
            activity_leds_record(bus_map[bus_idx].led, now);
        }
    }

    if (any_received) {
        activity_leds_record(ACTIVITY_USB, now);
    }
}

// CAN -> TX over USB
static void process_usb_tx_frames(void) {
    timestamped_frame_t packet[MAX_FRAMES_PER_PACKET];
    size_t count = 0U;
    while (count < MAX_FRAMES_PER_PACKET && xQueueReceive(can_queue, &packet[count], 0U) == pdTRUE) {
        count++;
    }
    if (count == 0U) {
        // no frames to send
        return;
    }

    // USB IRQ runs above the RTOS syscall priority
    // PRIMASK excludes it across the configuration check and PMA write
    uint32_t saved_primask = __get_PRIMASK();
    __disable_irq();
    if (usb_bulk_in_enabled()) {
        // Best effort: discard this batch if IN is busy
        uint16_t packet_length = (uint16_t)(count * sizeof(packet[0]));
        if (PHAL_USB_write(PHAL_USB_DATA_ENDPOINT, packet, packet_length)) {
            activity_leds_record(ACTIVITY_USB, xTaskGetTickCount());
        }
    }
    __set_PRIMASK(saved_primask);

    // Unconfigured/halted batches are discarded
}

void usb_periodic(void) {
    process_usb_rx_frames();
    process_usb_tx_frames();
}