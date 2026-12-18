/**
 * @file tim.h
 * @brief Basic timer driver for the STM32G4
 * @author Aditya Saini (saini91@purdue.edu)
 * @author Amruth Nadimpally
 *
 * Sets a timer up to count at a given frequency. When the counter hits the
 * top it wraps back to 0. If you turned the interrupt on,
 * PHAL_TIM_updateCallback() runs each time that happens.
 *
 * A timer can instead be set up to measure a PWM input (period and high time)
 * with PHAL_TIM_initPwmInput(). Each finished cycle is passed to
 * PHAL_TIM_pwmInputCallback().
 *
 * Works with TIM1-TIM8, TIM15-TIM17, and TIM20.
 * Don't use the same timer with PHAL_PWM. Both write the same registers.
 *
 * This driver defines the TIM IRQ handlers (including TIM1_BRK_TIM15,
 * TIM1_TRG_COM_TIM17, TIM6_DAC, and TIM7_DAC), so don't define them in your
 * application. Override the weak callbacks instead.
 */

#ifndef PHAL_G4_TIM_H
#define PHAL_G4_TIM_H

#include <stdbool.h>
#include <stdint.h>

#include "stm32g474xx.h"

/**
 * @brief PWM input setup for PHAL_TIM_initPwmInput().
 */
typedef struct {
    uint32_t tick_hz;      /*!< Counter rate in Hz. Sets the resolution and the longest cycle (65536 ticks) */
    uint32_t irq_priority; /*!< NVIC priority of the capture interrupt, 0 (highest) through 15 */
    uint8_t channel;       /*!< Timer channel the signal is wired to, 1 or 2 */
    uint8_t filter;        /*!< Input filter (ICxF), 0 (off) through 15. Applied to both channels */
} PHAL_TIM_PwmInputConfig_t;

/**
 * @brief One measured PWM cycle. Both times are in timer ticks (see tick_hz).
 */
typedef struct {
    uint32_t period_ticks; /*!< Rising edge to the next rising edge */
    uint32_t high_ticks;   /*!< Rising edge to the falling edge */
    bool valid;            /*!< false if the cycle was longer than 65536 ticks, had no falling edge, or a capture was missed */
} PHAL_TIM_PwmInput_t;

/**
 * @brief Set up a timer so it overflows at frequency_hz.
 *
 * Call PHAL_RCC_init() first. The timer is left stopped at 0.
 * Call PHAL_TIM_start() when you want it to run.
 *
 * @param tim Timer peripheral instance
 * @param frequency_hz Desired overflow rate in Hz
 * @return true on success; false if tim is nullptr, unsupported, or
 *         frequency_hz is 0 or out of range
 */
bool PHAL_TIM_init(TIM_TypeDef *tim, uint32_t frequency_hz);

/**
 * @brief Start the counter (and capture channels if configured for PWM input).
 *
 * @param tim Timer peripheral instance
 * @return true on success; false if tim is not a supported timer
 */
bool PHAL_TIM_start(TIM_TypeDef *tim);

/**
 * @brief Stop the counter (and capture channels if configured for PWM input).
 *
 * The count stays where it is.
 *
 * @param tim Timer peripheral instance
 * @return true on success; false if tim is not a supported timer
 */
bool PHAL_TIM_stop(TIM_TypeDef *tim);

/**
 * @brief Read the current counter value.
 *
 * @param tim Timer peripheral instance
 * @return Current counter ticks, or 0 if tim is not a supported timer
 */
uint32_t PHAL_TIM_getCount(TIM_TypeDef *tim);

/**
 * @brief Read how fast the counter ticks in Hz.
 *
 * Useful for converting a counter value into elapsed time.
 *
 * @param tim Timer peripheral instance
 * @return Counter tick rate in Hz, or 0 if tim is not a supported timer
 */
uint32_t PHAL_TIM_getTickHz(TIM_TypeDef *tim);

/**
 * @brief Enable the update interrupt so PHAL_TIM_updateCallback() runs on each overflow.
 *
 * TIM1 and TIM16 share one NVIC vector, so they share a priority.
 *
 * @param tim Timer peripheral instance
 * @param priority NVIC priority, 0 (highest) through 15
 * @return true on success; false if tim is unsupported or priority is out of range
 */
bool PHAL_TIM_enableUpdateIrq(TIM_TypeDef *tim, uint32_t priority);

/**
 * @brief Disable the update interrupt. The timer keeps counting.
 *
 * @param tim Timer peripheral instance
 * @return true on success; false if tim is not a supported timer
 */
bool PHAL_TIM_disableUpdateIrq(TIM_TypeDef *tim);

/**
 * @brief Set up a timer to measure a PWM input.
 *
 * Call PHAL_RCC_init() first, and route the pin to the timer channel with
 * PHAL_GPIO_init(). The timer is left stopped. Call PHAL_TIM_start() when you
 * want it to run.
 *
 * Only TIM1-TIM5, TIM8, TIM15, and TIM20 can do this. The counter is 16 bits
 * on every timer, so a cycle longer than 65536 ticks comes back with
 * valid = false.
 *
 * @param tim Timer to use
 * @param config Setup to apply. Must not be nullptr
 * @return true if it worked, false if config is nullptr or out of range, tim
 *         can't do PWM input, or tick_hz can't be reached from the timer clock
 */
bool PHAL_TIM_initPwmInput(TIM_TypeDef *tim, const PHAL_TIM_PwmInputConfig_t *config);

/**
 * @brief Weak callback run when a timer overflows with its update interrupt on.
 *
 * Called from the timer's interrupt handler. Keep overrides short and
 * non-blocking. There is one callback for every timer, so check tim if more
 * than one has the interrupt on. The default implementation does nothing.
 *
 * @param tim Timer that overflowed
 */
extern void PHAL_TIM_updateCallback(TIM_TypeDef *tim);

/**
 * @brief Weak callback run once per measured PWM cycle.
 *
 * Called from the timer's capture interrupt handler on each rising edge. Keep
 * overrides short and non-blocking. There is one callback for every timer, so
 * check tim if more than one is measuring PWM. The default implementation
 * does nothing.
 *
 * @param tim Timer that measured the cycle
 * @param capture The cycle that just finished. Check valid before using it
 */
extern void PHAL_TIM_pwmInputCallback(TIM_TypeDef *tim, PHAL_TIM_PwmInput_t capture);

#endif // PHAL_G4_TIM_H
