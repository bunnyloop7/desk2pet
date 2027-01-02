export interface Point { x: number; y: number }
export interface Rect { x: number; y: number; width: number; height: number }

export type ActionKind =
  | 'Walk' | 'Run' | 'Jump' | 'Land' | 'Climb' | 'Splat' | 'Sit' | 'DangleLegs' | 'Hang' | 'Peek'
  | 'Stand' | 'Loaf' | 'Sleep' | 'Stretch' | 'LookAt' | 'Stalk' | 'PawTap' | 'Startle' | 'GrabStart'
  | 'HoldScruff' | 'HoldArmpits' | 'HoldBelly' | 'HoldBottom' | 'Squirm' | 'Fly';

export type GrabZone = 'Scruff' | 'Armpits' | 'Belly' | 'Bottom' | 'Tail';
export type InputEvent = 'PrimaryDown' | 'PrimaryUp' | 'SecondaryDown' | 'KeyActivity';
export type PetCommand = 'ComeHere' | 'Sit' | 'Sleep' | { HideFor: number | null } | { ExcludeApp: string };
export type WindowEvent =
  | { Moved: { dx: number; dy: number; speed_px_s: number } }
  | { Resized: Rect }
  | 'Minimized' | 'Closed' | 'Maximized' | 'Occluded';
export type ShellRequest =
  | 'QueryWindowList' | 'UnwatchWindow' | 'StopFullscreenPoll' | 'ClearStuckHold'
  | { WatchWindow: number }
  | { PollFullscreenWindow: { window_id: number; interval_ms: number } };

export interface DisplayInfo {
  display_id: string;
  frame: Rect;
  work_area: Rect;
  dock_rect: Rect | null;
  scale_factor: number;
  refresh_hz: number;
  is_primary: boolean;
  notch_inset_top: number;
}

export interface WindowSnapshot {
  id: number;
  owner_name: string;
  bounds: Rect;
  z_order: number;
  is_visible: boolean;
  is_minimized: boolean;
  is_maximized: boolean;
  is_transparent: boolean;
  alpha: number;
  is_click_through: boolean;
  is_on_current_desktop: boolean;
  is_self: boolean;
  is_regular_app: boolean;
  is_cloaked: boolean;
  is_box?: boolean;
  parent_window_id?: number | null;
}

export const MAX_PETS = 8;
export const PET_SIZE = { min: 64, max: 320, initial: 85 } as const;

export function petSize(value: string | null): number {
  const px = Number(value);
  return Number.isInteger(px) && px >= PET_SIZE.min && px <= PET_SIZE.max ? px : PET_SIZE.initial;
}
export const PET_LOOKS = [
  'ink', 'ginger', 'calico',
  'beagle', 'corgi', 'dachshund',
  'snow', 'lop', 'dutch',
  'red_fox', 'fennec', 'red_panda',
  'panda', 'teddy', 'polar',
  'golden', 'pearl', 'capybara',
] as const;
export type PetLook = (typeof PET_LOOKS)[number];

export type SoundCue =
  | 'land'
  | 'summon'
  | 'focus_done'
  | { stroke: string }
  | { paw_tap: string }
  | { grab: string };

export interface PetConfig {
  look?: PetLook;
  friends?: PetLook[];
  activity_range: 'quiet' | 'normal' | 'free';
  liveliness: 'quiet' | 'normal' | 'active';
  size_px: number;
  sound_enabled?: boolean;
  reduced_motion: boolean;
  on_battery: boolean;
  power_saver?: boolean;
  direct_grab?: boolean;
  excluded_apps: string[];
  convention: 'mac_os' | 'windows';
}

export interface FocusStatus {
  remaining_ms: number;
  total_ms: number;
  paused: boolean;
}

export interface ToyState {
  position: Point;
  velocity: Point;
  radius: number;
  rotation: number;
  expires_at_ms: number;
  caught: boolean;
}

export type FocusCommand = { start: number } | 'cancel';

export interface PetInput {
  now_ms: number;
  local_hour: number;
  cursor: Point;
  primary_down?: boolean;
  shift_down?: boolean;
  input_lost?: boolean;
  events?: InputEvent[];
  windows?: WindowSnapshot[];
  window_events?: WindowEvent[];
  targeted_window_events?: [number, WindowEvent][];
  active_window?: Rect | null;
  pointed_box?: Rect;
  displays_changed?: DisplayInfo[];
  summon?: boolean;
  hide?: boolean;
  commands?: PetCommand[];
  together?: 'Look' | 'Sit' | 'Sleep' | 'FollowTrain';
  focus_command?: FocusCommand;
  toss_toy?: Point;
}

export interface StepOutput {
  position: Point;
  facing: 'Left' | 'Right';
  mode: 'Floor' | 'Perch';
  action: ActionKind;
  visible: boolean;
  hold: { position: Point; swing_angle: number; stretch: number; width_ratio: number; limb_lag: number } | null;
  input_window_enabled: boolean;
  cursor_shape: 'Default' | 'Hand';
  interest: number;
  sound_cue?: SoundCue;
  requests: ShellRequest[];
  next_wake_ms: number | null;
}

export interface Color { r: number; g: number; b: number; a: number }
interface Style { fill: Color | null; stroke: Color | null; stroke_width: number }

export type Shape = Style & (
  | { type: 'capsule'; x1: number; y1: number; x2: number; y2: number; radius: number }
  | { type: 'ellipse'; cx: number; cy: number; rx: number; ry: number; rotation: number }
  | { type: 'polygon'; points: [number, number][] }
  | { type: 'polyline'; points: [number, number][] }
  | { type: 'arc'; cx: number; cy: number; radius: number; start: number; end: number }
);

export interface Part {
  kind: string;
  x: number;
  y: number;
  rotation_rad: number;
  scale_x: number;
  scale_y: number;
  z_index: number;
  alpha: number;
  shapes: Shape[];
}

export interface PackReport {
  valid: boolean;
  prefix: string;
  frame_count: number;
  missing_required: number[];
  missing_optional: number[];
  ignored_scripts: number;
  estimated_cache_bytes: number;
  errors: { file: string; reason: string }[];
}

export interface Rendered {
  step: StepOutput;
  frame: { size_px: number; parts: Part[]; bounding_box: Rect };
  others?: Pick<Rendered, 'step' | 'frame'>[];
  focus?: number;
  focus_timer?: FocusStatus;
  toy?: ToyState;
  debug: {
    support?: Point;
    contact?: 'push' | 'traverse';
    grab_zone: GrabZone | null;
    inspection?: [Point, number];
    watched_windows?: number[];
    sprite_frame?: number;
    surfaces: { window_id: number | null; kind: string; span_start: number; span_end: number; anchor_coord: number }[];
  };
}
