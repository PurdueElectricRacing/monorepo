/**
 * @file tim_priv.h
 * @author Aditya Saini (saini91@purdue.edu)
 * @brief Register-level helpers for the G4 timer driver
 */

#ifndef PHAL_TIM_PRIV_H
#define PHAL_TIM_PRIV_H

#include <stdbool.h>
#include <stdint.h>

#include "stm32g474xx.h"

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

void PHAL_TIM_priv_start(TIM_TypeDef *tim);
void PHAL_TIM_priv_stop(TIM_TypeDef *tim);

uint32_t PHAL_TIM_priv_getCount(TIM_TypeDef *tim);
uint32_t PHAL_TIM_priv_getPrescaler(TIM_TypeDef *tim);

/// Turn on the update interrupt. priority is 0 to 15.
bool PHAL_TIM_priv_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority);

void PHAL_TIM_priv_disableUpdateIrq(TIM_TypeDef *tim);

/**
 * @brief If this timer's update interrupt is pending, clear it and return true.
 * The IRQ handlers use this to see which timer actually fired.
 */
bool PHAL_TIM_priv_takeUpdate(TIM_TypeDef *tim);

#endif // PHAL_TIM_PRIV_H
