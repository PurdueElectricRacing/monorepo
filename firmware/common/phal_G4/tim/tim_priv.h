/**
 * @file tim_priv.h
 * @brief Register-level helpers for the G4 timer driver
 * @author Aditya Saini (saini91@purdue.edu)
 * @author Amruth Nadimpally
 */
#ifndef PHAL_G4_TIM_PRIV_H
#define PHAL_G4_TIM_PRIV_H

#include <stdbool.h>
#include <stdint.h>

#include "stm32g474xx.h"

#include "phal_G4/tim/tim.h"

// 16-bit counters and the prescaler both wrap after this many counts.
static constexpr uint32_t PHAL_TIM_PRIV_16BIT_COUNTS = 65'536U;

// ICxF is a 4-bit field.
static constexpr uint8_t PHAL_TIM_PRIV_MAX_INPUT_FILTER = 15U;

/// Turn on the clock for this timer. Returns false if we don't know tim.
bool PHAL_TIM_priv_enableClock(TIM_TypeDef *tim);

/// Timer input clock in Hz. Returns 0 if we don't know tim.
uint32_t PHAL_TIM_priv_getClockHz(TIM_TypeDef *tim);

/// TIM2 and TIM5 are 32-bit counters. Everything else we support is 16-bit.
bool PHAL_TIM_priv_is32Bit(TIM_TypeDef *tim);

/**
 * @brief Program the timer as a stopped up-counter.
 *
 * Overflow rate = timer clock / ((prescaler + 1) * (auto_reload + 1)).
 * Returns false if we don't know tim.
 */
bool PHAL_TIM_priv_initTimer(TIM_TypeDef *tim, uint16_t prescaler, uint32_t auto_reload);

/// Start the counter (and capture channels if PWM input is enabled).
void PHAL_TIM_priv_start(TIM_TypeDef *tim);

/// Stop the counter (and capture channels if PWM input is enabled).
void PHAL_TIM_priv_stop(TIM_TypeDef *tim);

/// Read the current counter register (CNT).
uint32_t PHAL_TIM_priv_getCount(TIM_TypeDef *tim);

/// Read the configured prescaler register (PSC).
uint32_t PHAL_TIM_priv_getPrescaler(TIM_TypeDef *tim);

/// Turn on the update interrupt. priority is 0 to 15.
bool PHAL_TIM_priv_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority);

/// Disable the update interrupt in DIER without changing NVIC state.
void PHAL_TIM_priv_disableUpdateIrq(TIM_TypeDef *tim);

/**
 * @brief If this timer's update interrupt is pending, clear it and return true.
 * The IRQ handlers use this to see which timer actually fired.
 */
bool PHAL_TIM_priv_takeUpdate(TIM_TypeDef *tim);

/**
 * @brief Program the timer for PWM input and turn on its capture interrupt.
 *
 * The timer is left stopped. channel is 1 or 2, filter is 0 to 15, and
 * priority is 0 to 15. Returns false if tim can't do PWM input.
 */
bool PHAL_TIM_priv_initPwmInput(TIM_TypeDef *tim, uint16_t prescaler, uint8_t channel, uint8_t filter, uint32_t priority);

/**
 * @brief If this timer has a new PWM cycle, read it into capture and return true.
 * Returns false if there's nothing new or the timer isn't in PWM input mode.
 */
bool PHAL_TIM_priv_takePwmInput(TIM_TypeDef *tim, PHAL_TIM_PwmInput_t *capture);

#endif // PHAL_G4_TIM_PRIV_H
