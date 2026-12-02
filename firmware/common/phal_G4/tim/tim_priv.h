/**
 * @file tim_priv.h
 * @author Aditya Saini (saini91@purdue.edu)
 * @brief G4 TIM PHAL private/register level implementation
 * @version 0.1
 */

#ifndef PHAL_G4_TIM_PRIV_H
#define PHAL_G4_TIM_PRIV_H

#include <stdbool.h>
#include <stdint.h>

#include "stm32g474xx.h"

/// PSC is 16 bits wide, so the counter clock divides by at most 65536.
static constexpr uint32_t TIM_PRIV_MAX_DIVIDER = 65536U;

/**
 * @brief Fixed hardware facts for one timer instance.
 */
typedef struct {
    TIM_TypeDef *periph;              /*!< Timer instance */
    volatile uint32_t *rcc_enable_rg; /*!< RCC enable register for this timer */
    uint32_t rcc_enable_msk;          /*!< Enable bit within rcc_enable_rg */
    IRQn_Type update_irq;             /*!< NVIC vector carrying this timer's update interrupt */
    bool on_apb2;                     /*!< Clocked from APB2; otherwise APB1 */
    uint32_t counter_max;             /*!< Largest ARR value: 0xFFFF, or 0xFFFFFFFF for TIM2/TIM5 */
} PHAL_TIM_HwMap_t;

/**
 * @brief Look up the hardware facts for a timer.
 * @return the timer's entry; nullptr if tim is not a supported timer
 */
const PHAL_TIM_HwMap_t *PHAL_TIM_priv_getHwMap(const TIM_TypeDef *tim);

/**
 * @brief Frequency of the clock feeding the timer's prescaler.
 * @return timer input clock in Hz
 */
uint32_t PHAL_TIM_priv_getClockHz(const PHAL_TIM_HwMap_t *map);

/**
 * @brief Enable the timer's clock and program it as a stopped up-counter.
 *
 * Update frequency = timer clock / ((prescaler + 1) * (auto_reload + 1)).
 *
 * @param map Timer to configure
 * @param prescaler Value written to PSC
 * @param auto_reload Value written to ARR; must be at least 1
 */
void PHAL_TIM_priv_configure(const PHAL_TIM_HwMap_t *map, uint16_t prescaler, uint32_t auto_reload);

/// Set CR1.CEN so the counter runs.
void PHAL_TIM_priv_start(TIM_TypeDef *tim);

/// Clear CR1.CEN so the counter holds its value.
void PHAL_TIM_priv_stop(TIM_TypeDef *tim);

/// @return the CNT register
uint32_t PHAL_TIM_priv_getCount(const TIM_TypeDef *tim);

/// @return the PSC register
uint32_t PHAL_TIM_priv_getPrescaler(const TIM_TypeDef *tim);

/**
 * @brief Unmask the timer's update interrupt and enable its NVIC vector.
 *
 * Clears any stale update flag first so the callback does not fire
 * immediately for an event that happened before this call.
 */
void PHAL_TIM_priv_enableUpdateIrq(const PHAL_TIM_HwMap_t *map, uint32_t irq_priority);

/// Mask the timer's update interrupt (DIER.UIE).
void PHAL_TIM_priv_disableUpdateIrq(TIM_TypeDef *tim);

/**
 * @brief Check for and acknowledge a pending update interrupt.
 *
 * Called from an IRQ handler. On a shared vector, this is how the handler
 * tells which timer raised it.
 *
 * @return true if tim's update interrupt is enabled and was pending (the flag
 *         is now cleared); false otherwise
 */
bool PHAL_TIM_priv_takeUpdate(TIM_TypeDef *tim);

#endif // PHAL_G4_TIM_PRIV_H
