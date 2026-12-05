/**
 * @file pin_defs.h
 * @brief "Driveline" (27.1) node pin definitions and related constants
 *
 * @author Irving Wang (irvingw@purdue.edu)
 */

#ifndef PIN_DEFS_H
#define PIN_DEFS_H

#include "phal_G4/gpio/gpio.h"

// Status LEDs (Active HIGH)
#define HEARTBEAT_LED_PORT  (GPIOB)
#define HEARTBEAT_LED_PIN   (6)
#define CONNECTION_LED_PORT (GPIOB)
#define CONNECTION_LED_PIN  (7)
#define ERROR_LED_PORT      (GPIOB)
#define ERROR_LED_PIN       (9)

// Board ID strap (P5 "Rear?": external 10k pull-up to 3V3; LOW = Rear, HIGH = Front)
#define BOARD_ID_REAR_PORT  (GPIOC)
#define BOARD_ID_REAR_PIN   (13)

// Shockpots (5V supply, 1k/2k -> 2/3 divider, Sallen-Key LPF)
#define SHOCKPOT_LEFT_GPIO_PORT  (GPIOB)
#define SHOCKPOT_LEFT_GPIO_PIN   (0)
#define SHOCKPOT_LEFT_ADC_CHNL   (15) // ADC1_IN15

#define SHOCKPOT_RIGHT_GPIO_PORT (GPIOB)
#define SHOCKPOT_RIGHT_GPIO_PIN  (1)
#define SHOCKPOT_RIGHT_ADC_CHNL  (1)  // ADC3_IN1

// Water Temps (52.3k pull-up to 5V, unity buffer + RC LPF)
#define WATER_TEMP1_GPIO_PORT (GPIOA)
#define WATER_TEMP1_GPIO_PIN  (5)
#define WATER_TEMP1_ADC_CHNL  (13) // ADC2_IN13

#define WATER_TEMP2_GPIO_PORT (GPIOA)
#define WATER_TEMP2_GPIO_PIN  (6)
#define WATER_TEMP2_ADC_CHNL  (3)  // ADC2_IN3

#define WATER_TEMP3_GPIO_PORT (GPIOA)
#define WATER_TEMP3_GPIO_PIN  (4)
#define WATER_TEMP3_ADC_CHNL  (17) // ADC2_IN17

#define WATER_TEMP4_GPIO_PORT (GPIOA)
#define WATER_TEMP4_GPIO_PIN  (3)
#define WATER_TEMP4_ADC_CHNL  (4)  // ADC1_IN4

// Auxiliary Analog Inputs
#define AMB_TEMP_GPIO_PORT    (GPIOA)
#define AMB_TEMP_GPIO_PIN     (7)
#define AMB_TEMP_ADC_CHNL     (4)  // ADC2_IN4 (52.3k pull-up to 5V)

#define ANALOG1_GPIO_PORT     (GPIOC)
#define ANALOG1_GPIO_PIN      (4)
#define ANALOG1_ADC_CHNL      (5)  // ADC2_IN5 (3.3k pull-up to 5V)

#define BRAKE_TEMP_GPIO_PORT  (GPIOC)
#define BRAKE_TEMP_GPIO_PIN   (5)
#define BRAKE_TEMP_ADC_CHNL   (11) // ADC2_IN11 (5V supply, 1k/2k -> 2/3 divider)

#define RAIL_24V_VS_GPIO_PORT (GPIOB)
#define RAIL_24V_VS_GPIO_PIN  (11)
#define RAIL_24V_VS_ADC_CHNL  (14) // ADC2_IN14 (47k/3.4k divider from 24V)

#endif // PIN_DEFS_H
