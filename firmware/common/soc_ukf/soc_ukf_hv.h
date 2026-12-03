/**
 * @file soc_ukf_hv.h
 * @brief HV pack cell model, filter parameters, and OCV -> SoC table
 *
 * @author Irving Wang (irvingw@purdue.edu)
 * @author Millan Kumar (kumar798@purdue.edu)
 */

#ifndef SOC_UKF_HV_H
#define SOC_UKF_HV_H

#include <stdint.h>

#include "lerp_lut.h"
#include "soc_ukf.h"

// Rate the filter is tuned for, the calling task must run at this period
static constexpr uint32_t SOC_UKF_HV_PERIOD_MS = 10;

static constexpr size_t SOC_UKF_HV_OCV_TO_SOC_SIZE = 11;
static const lut_entry_t SOC_UKF_HV_OCV_TO_SOC_ENTRIES[SOC_UKF_HV_OCV_TO_SOC_SIZE] = {
    {2.811f, 0.0f},
    {3.096f, 0.1f},
    {3.286f, 0.2f},
    {3.439f, 0.3f},
    {3.570f, 0.4f},
    {3.690f, 0.5f},
    {3.829f, 0.6f},
    {3.906f, 0.7f},
    {4.040f, 0.8f},
    {4.085f, 0.9f},
    {4.171f, 1.0f},
};
static LERP_LUT_INIT(SOC_UKF_HV_OCV_TO_SOC, SOC_UKF_HV_OCV_TO_SOC_ENTRIES, SOC_UKF_HV_OCV_TO_SOC_SIZE);

static constexpr soc_ukf_params_t SOC_UKF_HV_PARAMS = {
    .ecm = {
        .r0   = 0.0000100f,
        .r1   = 0.00804391f,
        .r2   = 0.00740416f,
        .tau1 = 0.140246f,
        .tau2 = 13.0688f,
        .Q    = 5.0f,
    },
    .prediction_dt = (float)SOC_UKF_HV_PERIOD_MS / 1000.0f,
    .Q = {{
        {4e-12f, 0.0f,  0.0f},
        {0.0f,   4e-8f, 0.0f},
        {0.0f,   0.0f,  4e-4f},
    }},
    .R     = 4e-4f,
    .alpha = 1.0f,
    .beta  = 2.0f,
    .kappa = 0.0f,
};

static constexpr mat3_t SOC_UKF_HV_INITIAL_COVARIANCE = {{
    {2.5e-3f, 0.0f, 0.0f},
    {0.0f, 4e-4f, 0.0f},
    {0.0f, 0.0f, 4e-4f},
}};

#endif // SOC_UKF_HV_H
