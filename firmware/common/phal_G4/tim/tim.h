/**
 * @file tim.h
 * @author Aditya Saini (saini91@purdue.edu)
 * @brief G4 TIM PHAL public API (timebase + update interrupt)
 * @version 0.1
 *
 * Runs a hardware timer as a free-running up-counter that overflows at a
 * requested rate. Each overflow is an "update event", which can optionally
 * fire PHAL_TIM_updateCallback() from interrupt context.
 *
 * Supported timers: TIM1-TIM8, TIM15-TIM17, TIM20.
 *
 * This module owns the update interrupt vectors of every supported timer.
 * A board that uses PHAL_TIM must not define these handlers itself (the link
 * fails with a duplicate symbol), and must not use the same timer for
 * PHAL_PWM, which programs the same PSC/ARR registers:
 *   TIM1_UP_TIM16_IRQHandler, TIM1_BRK_TIM15_IRQHandler,
 *   TIM1_TRG_COM_TIM17_IRQHandler, TIM2_IRQHandler, TIM3_IRQHandler,
 *   TIM4_IRQHandler, TIM5_IRQHandler, TIM6_DAC_IRQHandler,
 *   TIM7_DAC_IRQHandler, TIM8_UP_IRQHandler, TIM20_UP_IRQHandler
 */

#ifndef PHAL_G4_TIM_H
#define PHAL_G4_TIM_H

#include <stdbool.h>
#include <stdint.h>

#include "stm32g474xx.h"

/**
 * @brief Configure a timer to generate update events at frequency_hz.
 *
 * Enables the timer's peripheral clock and picks the smallest prescaler that
 * fits the period in the counter, which gives the finest counter resolution.
 * Integer division means the achieved rate can differ slightly from the
 * request; the period is rounded to the nearest timer clock tick.
 *
 * The timer is left stopped with its counter at 0. Call PHAL_TIM_start() to
 * begin counting. Call after PHAL_RCC_init(), since the timer clock is read
 * from RCC here and is not tracked if the clock tree changes later.
 *
 * @param tim Timer peripheral
 * @param frequency_hz Requested update (overflow) rate in Hz
 * @return true on success; false if tim is unsupported, frequency_hz is 0, or
 *         frequency_hz is too high for the timer clock (period under 2 ticks)
 */
bool PHAL_TIM_init(TIM_TypeDef *tim, uint32_t frequency_hz);

/**
 * @brief Start the counter.
 *
 * @param tim Timer peripheral previously configured with PHAL_TIM_init()
 * @return true on success; false if tim is unsupported
 */
bool PHAL_TIM_start(TIM_TypeDef *tim);

/**
 * @brief Stop the counter. The count is held, not reset.
 *
 * @param tim Timer peripheral
 * @return true on success; false if tim is unsupported
 */
bool PHAL_TIM_stop(TIM_TypeDef *tim);

/**
 * @brief Read the current counter value.
 *
 * Counts from 0 up to the reload value, then wraps on each update event.
 * One count lasts 1 / PHAL_TIM_getTickHz() seconds.
 *
 * @param tim Timer peripheral
 * @return the counter value; 0 if tim is unsupported
 */
uint32_t PHAL_TIM_getCount(const TIM_TypeDef *tim);

/**
 * @brief Rate at which the counter increments, after the prescaler.
 *
 * Use this to convert a PHAL_TIM_getCount() difference into time.
 *
 * @param tim Timer peripheral previously configured with PHAL_TIM_init()
 * @return counter tick rate in Hz; 0 if tim is unsupported
 */
uint32_t PHAL_TIM_getTickHz(const TIM_TypeDef *tim);

/**
 * @brief Call PHAL_TIM_updateCallback() on every update event of tim.
 *
 * TIM1 shares its update vector with TIM16, so their priorities are the same
 * NVIC setting; the last call for either wins.
 *
 * @param tim Timer peripheral
 * @param irq_priority NVIC priority, 0 (highest) to 15
 * @return true on success; false if tim is unsupported or the priority is out
 *         of range
 */
bool PHAL_TIM_enableUpdateIrq(TIM_TypeDef *tim, uint32_t irq_priority);

/**
 * @brief Stop calling PHAL_TIM_updateCallback() for tim.
 *
 * The timer keeps counting. The NVIC line stays enabled because some vectors
 * are shared with other timers or the DAC; with the update interrupt masked
 * at the timer, this timer no longer raises it.
 *
 * @param tim Timer peripheral
 * @return true on success; false if tim is unsupported
 */
bool PHAL_TIM_disableUpdateIrq(TIM_TypeDef *tim);

/**
 * @brief Weak callback invoked on each update event of a timer whose update
 *        interrupt is enabled.
 *
 * Called from interrupt context. Keep overrides short and non-blocking, and
 * check tim when more than one timer has the interrupt enabled. The default
 * implementation does nothing.
 *
 * @param tim Timer that overflowed
 */
extern void PHAL_TIM_updateCallback(TIM_TypeDef *tim);

#endif // PHAL_G4_TIM_H
