/**
 * @file tim.h
 * @author Aditya Saini (saini91@purdue.edu)
 * @brief Basic timer driver for the STM32G4
 *
 * Sets a timer up to count at a given frequency. When the counter hits the
 * top it wraps back to 0. If you turned the interrupt on, your callback runs
 * each time that happens.
 *
 * Works with TIM1-TIM8, TIM15-TIM17, and TIM20.
 * Don't use the same timer with PHAL_PWM. Both write the same registers.
 */

#ifndef PHAL_TIM_H
#define PHAL_TIM_H

#include <stdbool.h>
#include <stdint.h>

#include "stm32g474xx.h"

/**
 * @brief Set up a timer so it overflows at frequency_hz.
 *
 * Call PHAL_RCC_init() first. The timer is left stopped at 0.
 * Call PHAL_TIM_start() when you want it to run.
 *
 * @return true if it worked, false if tim is NULL, not a timer we support,
 *         or frequency_hz is 0 or too fast
 */
bool PHAL_TIM_init(TIM_TypeDef *tim, uint32_t frequency_hz);

/// Start the counter. Returns false if tim is not a supported timer.
bool PHAL_TIM_start(TIM_TypeDef *tim);

/// Stop the counter. The count stays where it is.
bool PHAL_TIM_stop(TIM_TypeDef *tim);

/// Read the counter. Returns 0 if tim is not a supported timer.
uint32_t PHAL_TIM_getCount(TIM_TypeDef *tim);

/// How fast the counter ticks, in Hz. Useful for turning a count into time.
uint32_t PHAL_TIM_getTickHz(TIM_TypeDef *tim);

/**
 * @brief Run callback every time the timer overflows.
 *
 * priority is the NVIC priority, 0 (highest) through 15.
 * Pass NULL if you just want the interrupt flag cleared and nothing else.
 * TIM1 and TIM16 share one interrupt, so they share a priority.
 */
bool PHAL_TIM_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority, void (*callback)(TIM_TypeDef *which));

/// Stop calling the callback. The timer keeps counting.
bool PHAL_TIM_disableUpdateIrq(TIM_TypeDef *tim);

#endif // PHAL_TIM_H
