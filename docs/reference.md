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


### StopLimits

```json
{
  "crosscut_stop": null,
  "panel_stop": null,
  "rip_fence": null
}
```


### WorkshopOptions

```json
{
  "limits": {
    "max_material_cost": null,
    "max_sheet_count": null,
    "max_solves": 8,
    "max_waste_area": null
  },
  "max_layouts": 16,
  "max_open_sheets": 2,
  "max_staged_pieces": 512,
  "saw": {
    "batch_across_sheets": false,
    "machine": "table_saw",
    "min_usable_side": 0,
    "objective": "fewest_cuts",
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
  },
  "stops": {
    "crosscut_stop": null,
    "panel_stop": null,
    "rip_fence": null
  }
}
```


### MotionProfile

```json
{
  "load_seconds": 0.0,
  "mounted_tool": null,
  "rapid_acceleration": null
}
```


### CncOptions

```json
{
  "cache_bytes": 8388608,
  "max_output_operations": 4000000,
  "max_output_prerequisites": 16000000
}
```

On `wasm32`, `CncOptions` keeps `cache_bytes: 8388608` and defaults to `max_output_operations: 1000000` and `max_output_prerequisites: 4000000`.


### PrecisionOptions

```json
{
  "linearize": false,
  "max_deviation": 0.0,
  "origin": [
    0.0,
    0.0
  ],
  "output_unit": "mm",
  "resolution": null,
  "source_unit": "mm",
  "tool_clearances": null,
  "y_down": false
}
```
