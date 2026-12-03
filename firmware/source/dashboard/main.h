/**
 * @file main.c
 * @brief "Dashboard" node source code
 * 
 * @author Irving Wang (irvingw@purdue.edu)
 * @author Luke Oxley (lcoxley@purdue.edu)
 * @author Chris Mcgalliard (cpmcgalliard@gmail.com)
 */

#ifndef MAIN_H
#define MAIN_H

#include <stdint.h>
#include "phal_G4/adc/adc.h"
#include "phal_G4/gpio/gpio.h"

typedef volatile struct {
    uint16_t throttle1;
    uint16_t throttle2;
    uint16_t brake1_pressure;
    uint16_t brake2_pressure;
} raw_adc_values_t;
extern volatile raw_adc_values_t raw_adc_values;

extern PHAL_ADC_Handle_t adc_handle;

// On-board Status LEDs
#define HEARTBEAT_LED_PORT  (GPIOC)
#define HEARTBEAT_LED_PIN   (7)
#define ERROR_LED_PORT      (GPIOC)
#define ERROR_LED_PIN       (8)
#define CONNECTION_LED_PORT (GPIOC)
#define CONNECTION_LED_PIN  (9)

// External LEDs
#define IMD_LED_PORT   (GPIOB)
#define IMD_LED_PIN    (14)
#define BMS_LED_PORT   (GPIOB)
#define BMS_LED_PIN    (15)
#define PRCHG_LED_PORT (GPIOC)
#define PRCHG_LED_PIN  (6)

// Dashboard SDC / Health Control (IS_DASH_GOOD_3V3)
#define IS_DASH_GOOD_PORT (GPIOB)
#define IS_DASH_GOOD_PIN  (11)

// Main Button inputs
#define UP_BUTTON_PORT     (GPIOA)
#define UP_BUTTON_PIN      (3)
#define DOWN_BUTTON_PORT   (GPIOA)
#define DOWN_BUTTON_PIN    (4)
#define LEFT_BUTTON_PORT   (GPIOA)
#define LEFT_BUTTON_PIN    (5)
#define RIGHT_BUTTON_PORT  (GPIOB)
#define RIGHT_BUTTON_PIN   (0)
#define SELECT_BUTTON_PORT (GPIOB)
#define SELECT_BUTTON_PIN  (1)
#define START_BUTTON_PORT  (GPIOB)
#define START_BUTTON_PIN   (2)

// Steering Wheel Button inputs (2027 schematic: Button_1..6_DEBOUNCED)
#define BUTTON_1_PORT (GPIOC)
#define BUTTON_1_PIN  (10)
#define BUTTON_2_PORT (GPIOC)
#define BUTTON_2_PIN  (11)
#define BUTTON_3_PORT (GPIOC)
#define BUTTON_3_PIN  (12)
#define BUTTON_4_PORT (GPIOB)
#define BUTTON_4_PIN  (6)
#define BUTTON_5_PORT (GPIOB)
#define BUTTON_5_PIN  (7)
#define BUTTON_6_PORT (GPIOB)
#define BUTTON_6_PIN  (9)

// Steering Wheel Button logical aliases
#define REGEN_TOGGLE_PORT BUTTON_1_PORT
#define REGEN_TOGGLE_PIN  BUTTON_1_PIN
#define MARK_DATA_PORT    BUTTON_2_PORT
#define MARK_DATA_PIN     BUTTON_2_PIN
#define EBB_MINUS_PORT    BUTTON_3_PORT
#define EBB_MINUS_PIN     BUTTON_3_PIN
#define EBB_PLUS_PORT     BUTTON_4_PORT
#define EBB_PLUS_PIN      BUTTON_4_PIN
#define LAP_SET_PORT      BUTTON_5_PORT
#define LAP_SET_PIN       BUTTON_5_PIN
#define TV1_MINUS_PORT    BUTTON_6_PORT
#define TV1_MINUS_PIN     BUTTON_6_PIN

// Throttle
#define THROTTLE1_PORT        (GPIOC) // THRTL_MCU
#define THROTTLE1_PIN         (0)
#define THROTTLE1_ADC_CHANNEL (6)
#define THROTTLE2_PORT        (GPIOC) // THRTL_INV_MCU
#define THROTTLE2_PIN         (1)
#define THROTTLE2_ADC_CHANNEL (7)

// Brake Pressure
#define BRAKE1_PRESSURE_PORT        (GPIOC) // BRAKE1_MCU
#define BRAKE1_PRESSURE_PIN         (2)
#define BRAKE1_PRESSURE_ADC_CHANNEL (8)
#define BRAKE2_PRESSURE_PORT        (GPIOC) // BRAKE2_MCU
#define BRAKE2_PRESSURE_PIN         (3)
#define BRAKE2_PRESSURE_ADC_CHANNEL (9)

#endif // MAIN_H
