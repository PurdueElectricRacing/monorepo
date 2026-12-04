/**
 * @file race.c
 * @brief Race page implementation
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#include "race.h"

#include "nextion/nextion.h"
#include "can_library/generated/DASHBOARD.h"
#include "pedals.h"
#include "utils/max.h"
#include "dearunits/generated/dearunits.h"
#include "colors.h"
#include "lap_timer.h"


static inline void update_car_state_telemetry() {
    if (can_data.main_hb.is_stale()) {
        NXT_setText(CAR_STATE, "STALE");
        NXT_setFontColor(CAR_STATE, WHITE);
        NXT_setBorderColor(CAR_STATE, WHITE);
        NXT_setBackground(CAR_STATE, BLACK);
        return;
    }

    switch (can_data.main_hb.car_state) {
        case CAR_STATE_FATAL:
            NXT_setText(CAR_STATE, "FATAL");
            NXT_setFontColor(CAR_STATE, RED);
            NXT_setBorderColor(CAR_STATE, RED);
            NXT_setBackground(CAR_STATE, MUTED_RED);
            break;
        case CAR_STATE_IDLE:
            NXT_setText(CAR_STATE, "IDLE");
            NXT_setFontColor(CAR_STATE, WHITE);
            NXT_setBorderColor(CAR_STATE, WHITE);
            NXT_setBackground(CAR_STATE, BLACK);
            break;
        case CAR_STATE_PRECHARGING:
            NXT_setText(CAR_STATE, "PRECHARGING");
            NXT_setFontColor(CAR_STATE, YELLOW);
            NXT_setBorderColor(CAR_STATE, YELLOW);
            NXT_setBackground(CAR_STATE, MUTED_YELLOW);
            break;
        case CAR_STATE_ENERGIZED:
            NXT_setText(CAR_STATE, "ENERGIZED");
            NXT_setFontColor(CAR_STATE, GREEN);
            NXT_setBorderColor(CAR_STATE, GREEN);
            NXT_setBackground(CAR_STATE, MUTED_GREEN);
            break;
        case CAR_STATE_BUZZING:
            NXT_setText(CAR_STATE, "BUZZING");
            NXT_setFontColor(CAR_STATE, YELLOW);
            NXT_setBorderColor(CAR_STATE, YELLOW);
            NXT_setBackground(CAR_STATE, MUTED_YELLOW);
            break;
        case CAR_STATE_READY2DRIVE:
            NXT_setText(CAR_STATE, "READY2DRIVE");
            NXT_setFontColor(CAR_STATE, GREEN);
            NXT_setBorderColor(CAR_STATE, GREEN);
            NXT_setBackground(CAR_STATE, MUTED_GREEN);
            break;
    }
}

static inline void update_motor_telemetry() {
    if (can_data.INVA_TEMPS.is_stale()
        || can_data.INVB_TEMPS.is_stale()
        || can_data.INVC_TEMPS.is_stale()
        || can_data.INVD_TEMPS.is_stale()) {
        NXT_setFontColor(MOTOR_TEMP, WHITE);
        NXT_setText(MOTOR_TEMP, "S");
    } else {
        int16_t max_motor_temp = MAXOF(
            can_data.INVA_TEMPS.AMK_MotorTemp,
            can_data.INVB_TEMPS.AMK_MotorTemp,
            can_data.INVC_TEMPS.AMK_MotorTemp,
            can_data.INVD_TEMPS.AMK_MotorTemp
        );

        int16_t scaled_motor_temp = (int16_t)(max_motor_temp * UNPACK_COEFF_INVA_TEMPS_AMK_MOTORTEMP);
        uint16_t temp_color = temp_display_color(scaled_motor_temp);
        NXT_setFontColor(MOTOR_TEMP, temp_color);
        NXT_setTextFormatted(MOTOR_TEMP, "%dC", scaled_motor_temp);
    }
}

static inline void update_igbt_telemetry() {
    if (can_data.INVA_TEMPS.is_stale()
        || can_data.INVB_TEMPS.is_stale()
        || can_data.INVC_TEMPS.is_stale()
        || can_data.INVD_TEMPS.is_stale()) {
        NXT_setFontColor(IGBT_TEMP, WHITE);
        NXT_setText(IGBT_TEMP, "S");
    } else {
        int16_t max_igbt_temp = MAXOF(
            can_data.INVA_TEMPS.AMK_IGBTTemp,
            can_data.INVB_TEMPS.AMK_IGBTTemp,
            can_data.INVC_TEMPS.AMK_IGBTTemp,
            can_data.INVD_TEMPS.AMK_IGBTTemp
        );

        int16_t scaled_igbt_temp = (int16_t)(max_igbt_temp * UNPACK_COEFF_INVA_TEMPS_AMK_IGBTTEMP);
        uint16_t temp_color = temp_display_color(scaled_igbt_temp);
        NXT_setFontColor(IGBT_TEMP, temp_color);
        NXT_setTextFormatted(IGBT_TEMP, "%dC", scaled_igbt_temp);
    }
}

static inline void update_pack_telemetry() {
    if (can_data.bms_voltages.is_stale()) {
        NXT_setText(BATT_VOLT, "S");
    } else {
        uint16_t scaled_voltage = (uint16_t)(can_data.bms_voltages.pack_voltage * UNPACK_COEFF_BMS_VOLTAGES_PACK_VOLTAGE);
        NXT_setTextFormatted(BATT_VOLT, "%dV", scaled_voltage);
    }

    if (can_data.bms_temps.is_stale()) {
        NXT_setFontColor(BATT_TEMP, WHITE);
        NXT_setText(BATT_TEMP, "S");
    } else {
        uint16_t temp_color = temp_display_color(can_data.bms_temps.max_cell_temp);
        NXT_setFontColor(BATT_TEMP, temp_color);
        NXT_setTextFormatted(BATT_TEMP, "%dC", can_data.bms_temps.max_cell_temp);
    }

    if (can_data.pack_analog.is_stale()) {
        NXT_setText(BATT_CURR, "S");
    } else {
        int16_t scaled_current = (int16_t)(can_data.pack_analog.pack_current * UNPACK_COEFF_PACK_ANALOG_PACK_CURRENT);
        NXT_setTextFormatted(BATT_CURR, "%dA", scaled_current);
    }
}

static inline void update_speed_telemetry() {
    if (can_data.INVA_CRIT.is_stale()
        || can_data.INVB_CRIT.is_stale()
        || can_data.INVC_CRIT.is_stale()
        || can_data.INVD_CRIT.is_stale()) {
        NXT_setText(SPEED, "S");
        return;
    }

    if (can_data.INVC_CRIT.AMK_ActualSpeed < 0) {
        NXT_setText(SPEED, "NEG");
        return;
    }

    int16_t max_motor_rpm = MAXOF(
        can_data.INVA_CRIT.AMK_ActualSpeed,
        can_data.INVB_CRIT.AMK_ActualSpeed,
        can_data.INVC_CRIT.AMK_ActualSpeed,
        can_data.INVD_CRIT.AMK_ActualSpeed
    );
    revolutions_per_minute_t motor_rpm = {(float)max_motor_rpm};

    // vehicle constants
    static constexpr inch_t WHEEL_RADIUS_IN = {8.0f};
    static constexpr float GEAR_RATIO       = 12.51f;

    // radial speed to linear speed (assuming no slip)
    revolutions_per_minute_t wheel_rpm = DU_DIVIDE(motor_rpm, GEAR_RATIO);
    radians_per_second_t wheel_rps     = DU_RADIANS_PER_SECOND_FROM(wheel_rpm);
    meter_t wheel_radius               = DU_METER_FROM(WHEEL_RADIUS_IN);
    meters_per_second_t vehicle_speed  = DU_MULTIPLY(wheel_rps, wheel_radius);

    // convert to mph for display
    miles_per_hour_t vehicle_mph = miles_per_hour_from_meters_per_second(vehicle_speed);
    NXT_setTextFormatted(SPEED, "%d", (int16_t)vehicle_mph.value);
}

static inline void update_pedal_telemetry() {
    // The nextion object expects [0-100]
    NXT_setValue(THROT_BAR, pedal_values.throttle);
    NXT_setValue(BRK_BAR, pedal_values.brake);
}

// this is diddy but whatever
static inline void update_tv_bar(char* obj_name, int16_t torque_req) {
    // The nextion object expects [0-100]
    if (torque_req < 0) { // regen
        uint16_t regen_req = (uint16_t)(torque_req * -1);
        NXT_setFontColor(obj_name, GREEN);
        NXT_setValue(obj_name, regen_req);
    } else { // vector request
        uint16_t scaled_req = (uint16_t)(torque_req / 2.1f);
        NXT_setFontColor(obj_name, BLUE);
        NXT_setValue(obj_name, scaled_req);
    }
}

static inline void update_tv_telemetry() {
    update_tv_bar(FR_BAR, can_data.vcu_torque_request.front_right);
    update_tv_bar(FL_BAR, can_data.vcu_torque_request.front_left);
    update_tv_bar(RL_BAR, can_data.vcu_torque_request.rear_left);
    update_tv_bar(RR_BAR, can_data.vcu_torque_request.rear_right);
}

static inline time_display_t format_time_ms(uint32_t raw_time_ms) {
    uint32_t raw_minutes = raw_time_ms / 60000U;
    uint32_t raw_seconds = (raw_time_ms / 1000U) % 60U;
    uint32_t raw_centiseconds = (raw_time_ms / 10U) % 100U;
    time_display_t format_time = {
        .minutes = raw_minutes,
        .seconds = raw_seconds,
        .centiseconds = raw_centiseconds,
    };
    return format_time;
}

static inline void update_diff_time(uint32_t curr_elapsed_ms, uint32_t best_lap_ms) {
    if (best_lap_ms == 0U) {
        NXT_setFontColor(LAP_TIME, WHITE);
        NXT_setText(LAP_TIME, " --:--.--");
        return;
    }

    uint32_t diff_time_ms = 0;
    char diff_sign_char = ' ';
    uint16_t diff_color = WHITE;
    
    if (curr_elapsed_ms > best_lap_ms) {
        diff_time_ms = curr_elapsed_ms - best_lap_ms;
        diff_sign_char = '+';
        diff_color = RED;
    }
    else if (curr_elapsed_ms < best_lap_ms) {
        diff_time_ms = best_lap_ms - curr_elapsed_ms;
        diff_sign_char = '-';
        diff_color = GREEN;
    }

    time_display_t diff_time_disp = format_time_ms(diff_time_ms);

    NXT_setFontColor(LAP_TIME, diff_color);
    NXT_setTextFormatted(
        LAP_TIME, 
        "%c%02lu:%02lu.%02lu",
        diff_sign_char,
        (unsigned long)diff_time_disp.minutes,
        (unsigned long)diff_time_disp.seconds,
        (unsigned long)diff_time_disp.centiseconds
    );
}

static inline void update_lap_time_telemetry() {
    uint32_t curr_elapsed_ms = lap_timer_elapsed_ms();
    time_display_t curr_time_disp = format_time_ms(curr_elapsed_ms);

    uint32_t best_lap_ms = lap_timer_best_time_ms();
    time_display_t best_time_disp = format_time_ms(best_lap_ms);

    NXT_setTextFormatted(
        CURRENT_TIME,
        "%02lu:%02lu.%02lu",
        (unsigned long)curr_time_disp.minutes,
        (unsigned long)curr_time_disp.seconds,
        (unsigned long)curr_time_disp.centiseconds
    );

    NXT_setTextFormatted(
        BEST_TIME,
        "%02lu:%02lu.%02lu",
        (unsigned long)best_time_disp.minutes,
        (unsigned long)best_time_disp.seconds,
        (unsigned long)best_time_disp.centiseconds
    );

    update_diff_time(curr_elapsed_ms, best_lap_ms);
}

/**
 * @brief Updates telemetry data on the race dashboard LCD display
 *
 * Only updates on race page. Displays 'S' for stale values.
 */
void race_telemetry_update() {
    update_pedal_telemetry();
    update_car_state_telemetry();
    update_speed_telemetry();
    update_motor_telemetry();
    update_igbt_telemetry();
    update_pack_telemetry();
    update_tv_telemetry();
    update_lap_time_telemetry();
}