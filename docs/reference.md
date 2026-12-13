# Planning defaults

### CutPlanOptions1D

```json
{
  "cut_cost": null,
  "fence_reset_cost": null,
  "preset": "chop_saw"
}
```


### CutPlanOptions2D

```json
{
  "cut_cost": null,
  "fence_reset_cost": null,
  "preset": "table_saw",
  "rotate_cost": null,
  "tool_up_down_cost": null,
  "travel_cost": null
}
```


### CutPlanPresetCosts

```json
{
  "chop_saw": {
    "cut_cost": 1.0,
    "fence_reset_cost": 0.3
  },
  "cnc_router": {
    "cut_cost": 1.0,
    "fence_reset_cost": 0.0,
    "rotate_cost": 0.0,
    "tool_up_down_cost": 0.2,
    "travel_cost": 0.01
  },
  "panel_saw": {
    "cut_cost": 1.0,
    "fence_reset_cost": 0.3,
    "rotate_cost": 5.0,
    "tool_up_down_cost": 0.0,
    "travel_cost": 0.0
  },
  "table_saw": {
    "cut_cost": 1.0,
    "fence_reset_cost": 0.5,
    "rotate_cost": 2.0,
    "tool_up_down_cost": 0.0,
    "travel_cost": 0.0
  }
}
```


### ReuseOptions2D

```json
{
  "max_candidate_solves": 6,
  "max_future_parts": 256,
  "max_material_cost": null,
  "max_sheet_count": null
}
```


### SawPlanOptions2D

```json
{
  "batch_across_sheets": false,
  "machine": "table_saw",
  "min_usable_side": 0,
  "objective": "weighted_effort",
  "search": {
    "baseline_max_states": 20000,
    "beam_width": 32,
    "max_states": 4000
  },
  "weights": {
    "cut": 1.0,
    "handling": 1.0,
    "initial_setup": 5.0,
    "rotation": 2.0,
    "setup_change": 5.0
  }
}
```


### SawSearchLimits2D

```json
{
  "baseline_max_states": 20000,
  "beam_width": 32,
  "max_states": 4000
}
```


### SawWeights2D

```json
{
  "cut": 1.0,
  "handling": 1.0,
  "initial_setup": 5.0,
  "rotation": 2.0,
  "setup_change": 5.0
}
```
