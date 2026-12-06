#include "g4_testing.h"

#if (G4_TESTING_CHOSEN == TEST_SOC_UKF)

#include "phal_G4/rcc/rcc.h"
#include "rtos/rtos.h"
#include "soc_ukf.h"

static constexpr uint32_t TEST_SOC_PERIOD_MS = 10;

static constexpr soc_ukf_params_t TEST_PARAMS = {
    .ecm = {
        .r0   = 0.015f,
        .r1   = 0.015f,
        .r2   = 0.015f,
        .tau1 = 100.0f,
        .tau2 = 1000.0f,
        .Q    = 5.0f,
    },
    .prediction_dt = (float)TEST_SOC_PERIOD_MS / 1000.0f,
    .Q  = {{
        {1e-6f, 0.0f,  0.0f},
        {0.0f,  1e-6f, 0.0f},
        {0.0f,  0.0f,  1e-6f},
    }},
    .R     = 1e-3f,
    .alpha = 1.0f,
    .beta  = 2.0f,
    .kappa = 0.0f,
};

static soc_ukf_t filter;
volatile float soc_estimate;

static void soc_estimation_periodic(void);

RTOS_DEFINE_TASK(soc_estimation_periodic, TEST_SOC_PERIOD_MS, TASK_PRIORITY_NORMAL, 2048);

int main(void) {
    const vec3_t initial_state = {0.63f, 0.01f, -0.005f};
    const mat3_t initial_covariance = {{
        {0.0025f,  0.0002f,  -0.0001f},
        {0.0002f,  0.0004f,   0.00005f},
        {-0.0001f, 0.00005f,  0.0003f},
    }};

    PHAL_RCC_init(PHAL_RCC_HSI_16MHZ);
    SOC_UKF_init(&filter, &TEST_PARAMS, initial_state, initial_covariance);

    RTOS_START_TASK(soc_estimation_periodic);
    vTaskStartScheduler();

    // Unreachable
    HardFault_Handler();
    return 0;
}

static void soc_estimation_periodic(void) {
    SOC_UKF_predict(&filter, 3.0f);
    SOC_UKF_update(&filter, 4.1f, 3.0f);
    soc_estimate = SOC_UKF_get_soc(&filter);
}

#endif // G4_TESTING_CHOSEN == TEST_SOC_UKF
