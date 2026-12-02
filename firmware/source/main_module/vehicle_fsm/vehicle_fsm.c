/**
 * @file vehicle_fsm.c
 * @brief Master vehicle state machine implementation
 * 
 * @author Irving Wang (irvingw@purdue.edu)
 */

#include "vehicle_fsm.h"

#include "fault_library/faults_common.h"
#include "can_library/generated/MAIN_MODULE.h"
#include "phal_G4/gpio/gpio.h"
#include "main.h"
#include "powertrain.h"
#include "torque_controller.h"

// Global data structures
car_t g_car = {
    .current_state     = CAR_STATE_FATAL,
    .next_state        = CAR_STATE_FATAL,
    .buzzer_start_time = 0,
    .brake_light       = false,
    .tsal_green_enable = false,
    .tsal_red_enable   = false,
    .buzzer_enable     = false,
};

static_assert(VEHICLE_FSM_PERIOD_MS == POWERTRAIN_PERIOD_MS);

static inline bool is_start_button_pressed() {
    if (can_data.start_button.is_pressed == false) {
        return false;
    }

    // "destructive read"
    can_data.start_button.is_pressed = false;
    return true;
}

static inline bool is_brakes_engaged() {
    static constexpr uint16_t BRAKES_ENGAGED_THRESHOLD = 10; // 10 %

    if (can_data.pedals.is_stale()) {
        return false;
    }

    return can_data.pedals.brake > BRAKES_ENGAGED_THRESHOLD;
}

static inline bool is_buzzing_time_elapsed() {
    // FSAE 2026 EV.9.7.2: The Ready to Drive Sound must be sounded continuously for minimum 1 second and maximum 3 seconds
    static constexpr uint32_t MIN_BUZZING_TIME_MS = 2500;

    return (xTaskGetTickCount() - g_car.buzzer_start_time >= MIN_BUZZING_TIME_MS);
}

static void update_brake_light() {
    // Hysteresis
    static constexpr uint16_t BRAKE_LIGHT_ON_THRESHOLD = 30;
    static constexpr uint16_t BRAKE_LIGHT_OFF_THRESHOLD = 10;

    if (can_data.pedals.is_stale()) {
        g_car.brake_light = true;
        return;
    }

    if (can_data.pedals.brake > BRAKE_LIGHT_ON_THRESHOLD) {
        g_car.brake_light = true;
    } else if (can_data.pedals.brake < BRAKE_LIGHT_OFF_THRESHOLD) {
        g_car.brake_light = false;
    }
}

static void update_tsal() {
    // FSAE 2027 EV.6.3.2: Lamp Check must start <= 1s after GLVMS ON and stay ON continuously for 2 to 6 seconds
    static constexpr uint32_t LAMP_CHECK_DURATION_MS = 4000;
    // FSAE 2027 EV.6.1.7.c: Flash 2.5 Hz to 5 Hz, 50% duty cycle (150 ms toggle = 300 ms period = 3.33 Hz)
    static constexpr uint32_t TSAL_RED_TOGGLE_MS = 150;
    static_assert(TSAL_RED_TOGGLE_MS % VEHICLE_FSM_PERIOD_MS == 0);

    uint32_t now = xTaskGetTickCount();

    if (now < LAMP_CHECK_DURATION_MS) {
        g_car.tsal_green_enable = true;
        g_car.tsal_red_enable   = true;
        return;
    }

    // FSAE 2027 EV.6.1.7:
    // - Green ON when no faults
    // - Red flashing 2.5-5 Hz when IMD or BMS faulted
    if (is_latched(FAULT_ID_SDC1_IMD) || is_latched(FAULT_ID_SDC2_BMS)) {
        g_car.tsal_green_enable = false;
        g_car.tsal_red_enable   = ((now / TSAL_RED_TOGGLE_MS) % 2) == 0;
    } else {
        g_car.tsal_green_enable = true;
        g_car.tsal_red_enable   = false;
    }
}

void vehicle_fsm_periodic(void) {
    // set default states
    g_car.current_state = g_car.next_state;
    g_car.next_state    = g_car.current_state; // explicit self loop
    // don't reset brake light so it hysteresis's
    g_car.buzzer_enable = false;

    torque_request_t torque_request = {0};
    update_brake_light();
    update_tsal();

    // update precharge status
    bool precharge_pin = PHAL_GPIO_read(NOT_PRECHARGE_COMPLETE_PORT, NOT_PRECHARGE_COMPLETE_PIN);
    update_fault(FAULT_ID_PRECHARGE_INCOMPLETE, precharge_pin == true);

    // any SDCs latched 1-16 (rear interlock or earlier) faults will cause a fatal state
    if (is_latched(FAULT_ID_SDC16_REAR_INTERLOCK)) {
        g_car.current_state = CAR_STATE_FATAL;
        g_car.next_state = CAR_STATE_FATAL;
    } else if (is_latched(FAULT_ID_SDC17_TSMS)) { // return to idle if TSMS is opened
        g_car.current_state = CAR_STATE_IDLE;
        g_car.next_state = CAR_STATE_IDLE;
    }

    switch (g_car.current_state) {
        case CAR_STATE_FATAL: {
            // nothing for now

            if (is_clear(FAULT_ID_SDC16_REAR_INTERLOCK)) {
                g_car.next_state = CAR_STATE_IDLE;
            }
            break;
        }
        case CAR_STATE_IDLE: {
            // do nothing for now

            if (is_clear(FAULT_ID_SDC17_TSMS)) { // TSMS is closed
                g_car.next_state = CAR_STATE_PRECHARGING;
            }
            break;
        }
        case CAR_STATE_PRECHARGING: {
            // do nothing for now

            if (is_clear(FAULT_ID_PRECHARGE_INCOMPLETE)) {
                g_car.next_state = CAR_STATE_ENERGIZED;
            }
            break;
        }
        case CAR_STATE_ENERGIZED: {
            // do nothing for now

            // FSAE 2026 EV.9.6.2: driver must engage the brakes and press a button to enter R2D
            bool is_driver_ready = is_start_button_pressed() && is_brakes_engaged();
            if (is_driver_ready && is_powertrain_ready()) {
                g_car.buzzer_start_time = xTaskGetTickCount();
                g_car.next_state = CAR_STATE_BUZZING;
            }
            break;
        }
        case CAR_STATE_BUZZING: {
            g_car.buzzer_enable = true;

            if (is_buzzing_time_elapsed()) {
                g_car.next_state = CAR_STATE_READY2DRIVE;
            }
            break;
        }
        case CAR_STATE_READY2DRIVE: {
            // FSAE 2026 EV.9.6.1: motors can only repond to apps in this state
            torque_request = torque_controller_get_request();

            if (is_start_button_pressed()) {
                g_car.next_state = CAR_STATE_ENERGIZED;
            }
            break;
        }
    }

    powertrain_set_torque_request(torque_request);
    powertrain_periodic();

    CAN_SEND_main_hb(g_car.current_state);

    PHAL_GPIO_write(BRAKE_LIGHT_PORT, BRAKE_LIGHT_PIN, g_car.brake_light);
    PHAL_GPIO_write(TSAL_GREEN_CTRL_PORT, TSAL_GREEN_CTRL_PIN, g_car.tsal_green_enable);
    PHAL_GPIO_write(TSAL_RED_CTRL_PORT, TSAL_RED_CTRL_PIN, g_car.tsal_red_enable);
    PHAL_GPIO_write(BUZZER_PORT, BUZZER_PIN, g_car.buzzer_enable);
}
