/**
 * @file tim_priv.c
 * @author Aditya Saini (saini91@purdue.edu)
 * @brief G4 TIM PHAL private/register level implementation
 * @version 0.1
 */

#include <stddef.h>

#include "common/phal_G4/tim/tim_priv.h"
#include "common/phal_G4/rcc/rcc.h"

static constexpr uint32_t TIM_PRIV_16BIT_MAX = 0xFFFFU;
static constexpr uint32_t TIM_PRIV_32BIT_MAX = 0xFFFFFFFFU;

static const PHAL_TIM_HwMap_t TIM_MAP[] = {
    /* APB2 timers */
    {
        .periph         = TIM1,
        .rcc_enable_rg  = &RCC->APB2ENR,
        .rcc_enable_msk = RCC_APB2ENR_TIM1EN,
        .update_irq     = TIM1_UP_TIM16_IRQn,
        .on_apb2        = true,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },
    {
        .periph         = TIM8,
        .rcc_enable_rg  = &RCC->APB2ENR,
        .rcc_enable_msk = RCC_APB2ENR_TIM8EN,
        .update_irq     = TIM8_UP_IRQn,
        .on_apb2        = true,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },
    {
        .periph         = TIM15,
        .rcc_enable_rg  = &RCC->APB2ENR,
        .rcc_enable_msk = RCC_APB2ENR_TIM15EN,
        .update_irq     = TIM1_BRK_TIM15_IRQn,
        .on_apb2        = true,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },
    {
        .periph         = TIM16,
        .rcc_enable_rg  = &RCC->APB2ENR,
        .rcc_enable_msk = RCC_APB2ENR_TIM16EN,
        .update_irq     = TIM1_UP_TIM16_IRQn,
        .on_apb2        = true,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },
    {
        .periph         = TIM17,
        .rcc_enable_rg  = &RCC->APB2ENR,
        .rcc_enable_msk = RCC_APB2ENR_TIM17EN,
        .update_irq     = TIM1_TRG_COM_TIM17_IRQn,
        .on_apb2        = true,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },
    {
        .periph         = TIM20,
        .rcc_enable_rg  = &RCC->APB2ENR,
        .rcc_enable_msk = RCC_APB2ENR_TIM20EN,
        .update_irq     = TIM20_UP_IRQn,
        .on_apb2        = true,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },

    /* APB1 timers */
    {
        .periph         = TIM2,
        .rcc_enable_rg  = &RCC->APB1ENR1,
        .rcc_enable_msk = RCC_APB1ENR1_TIM2EN,
        .update_irq     = TIM2_IRQn,
        .on_apb2        = false,
        .counter_max    = TIM_PRIV_32BIT_MAX,
    },
    {
        .periph         = TIM3,
        .rcc_enable_rg  = &RCC->APB1ENR1,
        .rcc_enable_msk = RCC_APB1ENR1_TIM3EN,
        .update_irq     = TIM3_IRQn,
        .on_apb2        = false,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },
    {
        .periph         = TIM4,
        .rcc_enable_rg  = &RCC->APB1ENR1,
        .rcc_enable_msk = RCC_APB1ENR1_TIM4EN,
        .update_irq     = TIM4_IRQn,
        .on_apb2        = false,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },
    {
        .periph         = TIM5,
        .rcc_enable_rg  = &RCC->APB1ENR1,
        .rcc_enable_msk = RCC_APB1ENR1_TIM5EN,
        .update_irq     = TIM5_IRQn,
        .on_apb2        = false,
        .counter_max    = TIM_PRIV_32BIT_MAX,
    },
    {
        .periph         = TIM6,
        .rcc_enable_rg  = &RCC->APB1ENR1,
        .rcc_enable_msk = RCC_APB1ENR1_TIM6EN,
        .update_irq     = TIM6_DAC_IRQn,
        .on_apb2        = false,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },
    {
        .periph         = TIM7,
        .rcc_enable_rg  = &RCC->APB1ENR1,
        .rcc_enable_msk = RCC_APB1ENR1_TIM7EN,
        .update_irq     = TIM7_DAC_IRQn,
        .on_apb2        = false,
        .counter_max    = TIM_PRIV_16BIT_MAX,
    },
};

static constexpr size_t TIM_PRIV_NUM_TIMERS = sizeof(TIM_MAP) / sizeof(TIM_MAP[0]);

const PHAL_TIM_HwMap_t *PHAL_TIM_priv_getHwMap(const TIM_TypeDef *tim) {
    for (size_t i = 0U; i < TIM_PRIV_NUM_TIMERS; i++) {
        if (TIM_MAP[i].periph == tim) {
            return &TIM_MAP[i];
        }
    }

    return nullptr;
}

uint32_t PHAL_TIM_priv_getClockHz(const PHAL_TIM_HwMap_t *map) {
    // The timer clock is 2x PCLK whenever the APB prescaler is not 1.
    // PHAL_RCC_init() always runs APB1/APB2 undivided, so it equals PCLK here.
    return map->on_apb2 ? PHAL_RCC_getAPB2ClockHz() : PHAL_RCC_getAPB1ClockHz();
}

void PHAL_TIM_priv_configure(const PHAL_TIM_HwMap_t *map, uint16_t prescaler, uint32_t auto_reload) {
    TIM_TypeDef *tim = map->periph;

    // Enable the register clock; the read-back waits for it to take effect
    // before the first register write below.
    *map->rcc_enable_rg |= map->rcc_enable_msk;
    (void)*map->rcc_enable_rg;

    // Stopped, edge-aligned up-counter with interrupts masked. Clears any
    // leftover mode bits from a previous user of the timer.
    tim->CR1  = 0U;
    tim->DIER = 0U;

    tim->PSC = prescaler;
    tim->ARR = auto_reload;
    tim->CNT = 0U;

    // URS: only a real counter overflow raises the update interrupt, so the
    // software update generated below cannot fire the callback.
    // ARPE: a later ARR change waits for the next overflow instead of
    // cutting the current period short.
    tim->CR1 = TIM_CR1_URS | TIM_CR1_ARPE;

    // PSC is buffered and only loads on an update event; force one now so
    // the first period already uses the new prescaler.
    tim->EGR = TIM_EGR_UG;

    tim->SR = 0U;
}

void PHAL_TIM_priv_start(TIM_TypeDef *tim) {
    tim->CR1 |= TIM_CR1_CEN;
}

void PHAL_TIM_priv_stop(TIM_TypeDef *tim) {
    tim->CR1 &= ~TIM_CR1_CEN;
}

uint32_t PHAL_TIM_priv_getCount(const TIM_TypeDef *tim) {
    return tim->CNT;
}

uint32_t PHAL_TIM_priv_getPrescaler(const TIM_TypeDef *tim) {
    return tim->PSC;
}

void PHAL_TIM_priv_enableUpdateIrq(const PHAL_TIM_HwMap_t *map, uint32_t irq_priority) {
    TIM_TypeDef *tim = map->periph;

    // SR flags are cleared by writing 0; writing 1 leaves a flag untouched.
    tim->SR = (uint32_t)~TIM_SR_UIF;
    tim->DIER |= TIM_DIER_UIE;

    NVIC_SetPriority(map->update_irq, irq_priority);
    NVIC_EnableIRQ(map->update_irq);
}

void PHAL_TIM_priv_disableUpdateIrq(TIM_TypeDef *tim) {
    tim->DIER &= ~TIM_DIER_UIE;
}

bool PHAL_TIM_priv_takeUpdate(TIM_TypeDef *tim) {
    if ((tim->DIER & TIM_DIER_UIE) == 0U || (tim->SR & TIM_SR_UIF) == 0U) {
        return false;
    }

    tim->SR = (uint32_t)~TIM_SR_UIF;

    // The flag clear can still be in the bus write buffer when the handler
    // returns; reading SR back forces it through, otherwise the still-high
    // interrupt line immediately re-enters the handler.
    (void)tim->SR;

    return true;
}
