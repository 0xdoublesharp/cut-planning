/// <reference lib="esnext.disposable" />
import type { OneDProblem, OneDSolution, Sheet2D, SheetLayout2D, Point2D, CurveSegment2D, IrregularProblem, IrregularSolution, TwoDProblem, TwoDSolution, Placement2D, TwoDOptions, CandidateOptions2D, IndexedSolution2D } from '@0xdoublesharp/bin-packing'
export type { OneDProblem, OneDSolution, Sheet2D, SheetLayout2D, Point2D, CurveSegment2D, IrregularProblem, IrregularSolution, TwoDProblem, TwoDSolution, Placement2D, TwoDOptions, CandidateOptions2D, IndexedSolution2D }
// ---------------------------------------------------------------------------
// Cut planning
// ---------------------------------------------------------------------------
// Note: Integer area and count fields exceeding Number.MAX_SAFE_INTEGER
// (2^53 - 1) lose precision when serialized through JSON numbers.

export type CutPlanPreset1D = 'chop_saw'

export interface CutPlanOptions1D {
  preset?: CutPlanPreset1D
  cut_cost?: number | null
  fence_reset_cost?: number | null
}

export interface EffectiveCosts1D {
  cut_cost: number
  fence_reset_cost: number
}

export type CutStep1D =
  | { kind: 'cut'; position: number; piece_name: string }
  | { kind: 'fence_reset'; new_position: number }

export interface BarCutPlan1D {
  stock_name: string
  bar_index_in_solution: number
  total_cost: number
  num_cuts: number
  num_fence_resets: number
  steps: CutStep1D[]
}

export interface CutPlanSolution1D {
  preset: CutPlanPreset1D
  effective_costs: EffectiveCosts1D
  bar_plans: BarCutPlan1D[]
  total_cost: number
}

export type CutPlanPreset2D = 'table_saw' | 'panel_saw' | 'cnc_router'

export interface CutPlanOptions2D {
  preset?: CutPlanPreset2D
  cut_cost?: number | null
  rotate_cost?: number | null
  fence_reset_cost?: number | null
  tool_up_down_cost?: number | null
  travel_cost?: number | null
}

export interface EffectiveCosts2D {
  cut_cost: number
  rotate_cost: number
  fence_reset_cost: number
  tool_up_down_cost: number
  travel_cost: number
}

export type CutAxis = 'vertical' | 'horizontal'

export type CutStep2D =
  | { kind: 'cut'; axis: CutAxis; position: number }
  | { kind: 'line_cut'; from_x: number; from_y: number; to_x: number; to_y: number }
  | { kind: 'rotate' }
  | { kind: 'fence_reset'; new_position: number }
  | { kind: 'tool_up' }
  | { kind: 'tool_down' }
  | { kind: 'travel'; to_x: number; to_y: number }

export interface SheetCutPlan2D {
  sheet_name: string
  sheet_index_in_solution: number
  total_cost: number
  num_cuts: number
  num_rotations: number
  num_fence_resets: number
  num_tool_ups: number
  travel_distance: number
  steps: CutStep2D[]
}

export interface CutPlanSolution2D {
  preset: CutPlanPreset2D
  effective_costs: EffectiveCosts2D
  sheet_plans: SheetCutPlan2D[]
  total_cost: number
}

export declare function plan1dCuts(problem: OneDProblem, solution: OneDSolution, options?: CutPlanOptions1D | null): CutPlanSolution1D
export declare function plan2dCuts(solution: TwoDSolution, options?: CutPlanOptions2D | null): CutPlanSolution2D
export declare function plan1d_cuts(problem: OneDProblem, solution: OneDSolution, options?: CutPlanOptions1D | null): CutPlanSolution1D
export declare function plan2d_cuts(solution: TwoDSolution, options?: CutPlanOptions2D | null): CutPlanSolution2D
// Workpiece-aware saw planner, schema version 1.
/** Geometry only; packing-result layouts are structurally compatible. */
export interface SawLayout2D {
  width: number;
  height: number;
  placements: Placement2D[];
}
/** Explicit source indices are required; names are labels, never identity keys. */
export interface SawJob2D {
  problem: TwoDProblem;
  layouts: SawLayout2D[];
  stock_indices: number[];
  demand_indices: number[][];
}
export type SawAxis2D = 'vertical' | 'horizontal';
export type ReferenceEdge2D = 'left' | 'top' | 'right' | 'bottom';
export type SawMachine2D = 'table_saw' | 'panel_saw';
export type SawSetupKind2D = 'rip_fence' | 'crosscut_stop' | 'panel_stop';
export type SawObjective2D = 'fewest_setup_changes' | 'fewest_cuts' | 'weighted_effort';
export interface SawSetup2D { kind: SawSetupKind2D; distance: number }
/** Effort units, not time or material price. All weights must be finite, 0 through 1e100. */
export interface SawWeights2D {
  cut: number;
  initial_setup: number;
  setup_change: number;
  rotation: number;
  handling: number;
}
export interface SawSearchLimits2D {
  max_states: number;
  beam_width: number;
  baseline_max_states: number;
}
export interface SawPlanOptions2D {
  machine?: SawMachine2D;
  objective?: SawObjective2D;
  weights?: Partial<SawWeights2D>;
  batch_across_sheets?: boolean;
  search?: Partial<SawSearchLimits2D>;
  min_usable_side?: number;
}
export interface SawRect2D { x: number; y: number; width: number; height: number }
export interface WorkpieceId2D { sheet_index: number; bounds: SawRect2D }
export interface PartId2D { sheet_index: number; placement_index: number }
export interface SawWorkpiece2D {
  id: WorkpieceId2D;
  parent: WorkpieceId2D | null;
  created_by: number | null;
  finished_part: PartId2D | null;
  usable_offcut: boolean;
}
export interface SawSegment2D { from_x: number; from_y: number; to_x: number; to_y: number }
export type SawAction2D =
  | { kind: 'handle' }
  | { kind: 'rotate'; quarter_turns: number }
  | { kind: 'setup'; setup: SawSetup2D; initial: boolean }
  | { kind: 'cut'; axis: SawAxis2D; reference_edge: ReferenceEdge2D; setting: number;
      kerf: number; kerf_region: SawRect2D; segment: SawSegment2D; children: WorkpieceId2D[] };
export interface SawOperation2D {
  id: number;
  workpiece: WorkpieceId2D;
  depends_on: number | null;
  action: SawAction2D;
}
export interface SawCounts2D {
  cuts: number;
  initial_setups: number;
  setup_changes: number;
  rotations: number;
  handling: number;
}
export type SawOptimality2D = 'heuristic' | 'optimal_within_candidate_model';
export interface SawSearchReport2D {
  limits: SawSearchLimits2D;
  baseline_states: number;
  explored_states: number;
  budget_exhausted: boolean;
  beam_pruned: boolean;
  /** Equivalent future states rejected by operation-count dominance. */
  dominated_states: number;
  /** Peak dominance storage in scalar units, at most 65,536. */
  peak_dominance_units: number;
  /** Some moves bypassed a full cache without being discarded. */
  dominance_table_saturated: boolean;
  optimality: SawOptimality2D;
  baseline_effort_score: number;
  baseline_counts: SawCounts2D;
}
/** Diagram references, not an independently executable per-sheet plan. */
export interface SawSheetView2D {
  sheet_index_in_solution: number;
  stock_index: number;
  operation_ids: number[];
}
export interface SawPlan2D {
  schema_version: number;
  machine: SawMachine2D;
  objective: SawObjective2D;
  batch_across_sheets: boolean;
  operations: SawOperation2D[];
  workpieces: SawWorkpiece2D[];
  sheet_views: SawSheetView2D[];
  counts: SawCounts2D;
  effective_weights: SawWeights2D;
  effort_score: number;
  search: SawSearchReport2D;
}
/** Plan a physical saw job. Execute operations in order; sheet views are diagram references. */
export function plan2dSawCuts(job: SawJob2D, options?: SawPlanOptions2D | null): SawPlan2D;

export interface EvaluatedSawLayout2D {
  solution: TwoDSolution;
  plan: SawPlan2D;
  stock_indices: number[];
  demand_indices: number[][];
}
export function evaluateSawLayouts(job: SawJob2D, options?: SawPlanOptions2D | null): EvaluatedSawLayout2D;

export interface Tool { feed_per_minute: number; clearance: number }
export interface Machine {
  tools: Tool[];
  rapid_per_minute: number;
  change_seconds: number;
  engage_seconds: number;
}
export interface Operation {
  tool: number;
  start: [number, number];
  end: [number, number];
  distance: number;
  after?: number[];
}
export interface Route {
  order: number[];
  tool_changes: number;
  rapid_distance: number;
  rapid_seconds: number;
  cutting_seconds: number;
  total_seconds: number;
  exact_order: boolean;
}
export interface SheetPlan {
  operations: Required<Operation>[];
  placement_indices: number[];
  route: Route;
}
export interface CncOptions {
  /** Repeated sheet cache budget. Zero disables caching. */
  cache_bytes?: number;
  /** Limits retained output in the collecting APIs. */
  max_output_operations?: number;
  max_output_prerequisites?: number;
}
export interface SheetRejection {
  sheet_count: number;
  sheet_index: number;
  resource: 'operations' | 'prerequisites';
  observed: number;
  limit: number;
}
export interface CncSummary {
  sheet_count: number;
  operation_count: number;
  total_seconds: number;
  candidates_scored: number;
  rejections: SheetRejection[];
}
export interface PlannedSheet {
  sheet_index: number;
  stock_index: number;
  layout: SheetLayout2D;
  demand_indices: number[];
  copy_indices: number[];
  plan: SheetPlan;
}
/** Synchronous, single-pass iterator. Breaking out of a for-of loop closes it. */
export interface SheetStream<T, S = { sheet_count: number }> extends Iterable<T> {
  /** Immutable job metadata available even after disposal. */
  summary(): S;
  readonly status: 'ready' | 'completed' | 'cancelled' | 'failed';
  readonly delivered: number;
  /** Returns null at completion. Throws if the session was cancelled or failed. */
  nextSheet(): T | null;
  cancel(): void;
  dispose(): void;
  [Symbol.dispose](): void;
}
export interface JobPlan {
  packing: IndexedSolution2D;
  sheets: SheetPlan[];
  total_seconds: number;
  candidates_scored: number;
  rejections?: SheetRejection[];
}
export function planRoute(machine: Machine, operations: Operation[], profile?: MotionProfile | null): Route;
/** Select a layout once, then pull one routed sheet per request. */
export function startCnc(problem: TwoDProblem, machine: Machine, templates: Operation[][],
  options?: TwoDOptions | null, limits?: CandidateOptions2D | null, profile?: MotionProfile | null,
  config?: CncOptions | null): SheetStream<PlannedSheet, CncSummary>;
export function solveCnc(problem: TwoDProblem, machine: Machine, templates: Operation[][],
  options?: TwoDOptions | null, limits?: CandidateOptions2D | null, profile?: MotionProfile | null,
  config?: CncOptions | null): JobPlan;
/** Fastest candidate at each sheet count, fewest first. Only explicit material ceilings apply. */
export function solveCncBySheetCount(problem: TwoDProblem, machine: Machine, templates: Operation[][],
  options?: TwoDOptions | null, limits?: CandidateOptions2D | null, profile?: MotionProfile | null,
  config?: CncOptions | null): JobPlan[];
export function solveSaw(problem: TwoDProblem, saw?: SawPlanOptions2D | null,
  options?: TwoDOptions | null, limits?: CandidateOptions2D | null): EvaluatedSawLayout2D;

export interface Clearance2D { left?: number; right?: number; top?: number; bottom?: number }
export function solveSpaced(problem: TwoDProblem, gaps: Clearance2D[], minimum?: number | null): IndexedSolution2D | null;
export interface MotionProfile {
  rapid_acceleration?: number | null;
  load_seconds?: number;
  mounted_tool?: number | null;
}
export interface Contour {
  points: [number, number][];
  closed?: boolean;
  reversible?: boolean;
  tools: number[];
  after?: number[];
  common_line?: string | null;
}
export interface PlannedPath {
  sources: number[];
  points: [number, number][];
  operation: Required<Operation>;
}
export interface ContourPlan { paths: PlannedPath[]; route: Route; saved_distance: number }
export function planContours(machine: Machine, contours: Contour[], profile?: MotionProfile | null): ContourPlan;
export interface NestedSheet { plan: ContourPlan; placement_indices: number[] }
export function planIrregular(problem: IrregularProblem, solution: IrregularSolution, machine: Machine,
  tools: number[][], scale?: number | null, profile?: MotionProfile | null): NestedSheet[];

/** Validate the complete nest up front, then pull one sheet of toolpaths at a time. */
export function startIrregular(problem: IrregularProblem, solution: IrregularSolution, machine: Machine,
  tools: number[][], scale?: number | null, profile?: MotionProfile | null): SheetStream<NestedSheet>;

export interface PrecisionOptions {
  source_unit?: 'mm' | 'inch';
  output_unit?: 'mm' | 'inch';
  /** Machine home in source coordinates. */
  origin?: [number, number];
  y_down?: boolean;
  /** Positive grid step in output units. Rounding requires linearize. */
  resolution?: number | null;
  /** Combined rounding and chord error, in output units. */
  max_deviation?: number;
  linearize?: boolean;
  /** Fractional minima in output units, one per machine tool. Cannot lower Tool.clearance. */
  tool_clearances?: number[] | null;
}
export interface PrecisionPath {
  placement_index: number;
  component_index: number;
  hole_index: number | null;
  start: Point2D;
  segments: CurveSegment2D[];
  source_segments: number[];
  tool: number;
  after: number[];
  distance: number;
}
export interface PrecisionSheet { paths: PrecisionPath[]; route: Route }
/** Preserve analytic arcs and signed points. Supply machine settings in output units. */
export function planIrregularPrecise(problem: IrregularProblem, solution: IrregularSolution, machine: Machine,
  tools: number[][], precision?: PrecisionOptions | null, profile?: MotionProfile | null): PrecisionSheet[];
/** Validate the complete nest up front, then pull one sheet of CAD paths at a time. */
export function startIrregularPrecise(problem: IrregularProblem, solution: IrregularSolution, machine: Machine,
  tools: number[][], precision?: PrecisionOptions | null, profile?: MotionProfile | null): SheetStream<PrecisionSheet>;

export interface WorkshopOptions {
  saw?: SawPlanOptions2D;
  stops?: { rip_fence?: number | null; crosscut_stop?: number | null; panel_stop?: number | null };
  limits?: CandidateOptions2D;
  max_layouts?: number;
  max_open_sheets?: number;
  max_staged_pieces?: number;
}
export interface GuidePiece {
  label: string;
  id: WorkpieceId2D;
  next_pass: number | null;
  part: PartId2D | null;
  usable_offcut: boolean;
}
export interface GuideStep {
  pass: number;
  operation_id: number;
  input: GuidePiece;
  setup: SawSetup2D;
  repeat_setting: boolean;
  rotate_to: number | null;
  reference_edge: ReferenceEdge2D;
  kerf_region: SawRect2D;
  outputs: GuidePiece[];
}
export interface Tradeoff {
  total_seconds?: number;
  sheets: number;
  cost: number;
  waste: number;
  cuts: number;
  setups: number;
  effort: number;
  open: number;
  staged: number;
}
export interface WorkshopPlan {
  time?: { feed_seconds: number; action_seconds: number; load_seconds: number; total_seconds: number };
  best: EvaluatedSawLayout2D;
  steps: GuideStep[];
  pass_lower_bound: number;
  sheet_lower_bound: number;
  peak_open_sheets: number;
  peak_staged_pieces: number;
  frontier: Tradeoff[];
  layouts_scored: number;
  stopped: boolean;
}
export function solveWorkshop(problem: TwoDProblem, workshop?: WorkshopOptions | null,
  options?: TwoDOptions | null): WorkshopPlan;
export interface SawTiming {
  vertical_per_minute: number;
  horizontal_per_minute: number;
  load_seconds: number;
  pass_seconds: number;
  initial_setup_seconds: number;
  setup_change_seconds: number;
  rotation_seconds: number;
  handling_seconds: number;
}
/** Best feasible guide at each sheet count, fewest first. Only explicit material ceilings apply.
 * Timing replaces the saw objective with elapsed seconds including action costs, feed and loading. */
export function solveWorkshopBySheetCount(problem: TwoDProblem, workshop?: WorkshopOptions | null,
  options?: TwoDOptions | null, timing?: SawTiming | null): WorkshopPlan[];
export function renderSawGuide(job: WorkshopPlan, unit?: string): string;
export interface Material { grade: string; thickness: number; grain: 'none' | 'x' | 'y' }
export interface Remnant { id: number; material: Material; width: number; height: number }
export interface ForecastPart2D {
  width: number; height: number; quantity: number; can_rotate: boolean; weight: number;
}
export interface InventoryOrder {
  material: Material;
  kerf: number;
  available: Remnant[];
  next_id: number;
  forecast?: { demands: ForecastPart2D[] };
}
export interface InventoryPlan {
  workshop: WorkshopPlan;
  stocks: Sheet2D[];
  consumed: number[];
  available: Remnant[];
  next_id: number;
  forecast: {
    weighted_fulfillment: number;
    fulfilled_counts: number[];
    offcuts: {workpiece: WorkpieceId2D; stock_index: number; kerf: number}[];
    placements: {forecast_index: number; offcut_index: number; bounds: SawRect2D; rotated: boolean}[];
    evaluation_truncated: boolean;
  };
}
export function solveWithInventory(problem: TwoDProblem, inventory: InventoryOrder,
  workshop?: WorkshopOptions | null): InventoryPlan;
