@echo off
setlocal EnableExtensions DisableDelayedExpansion

if not defined VICTORY_GAME_DIR set "VICTORY_GAME_DIR=%~dp0..\GTA6.Xbox.v1.0.2.1"
if not exist "%VICTORY_GAME_DIR%\game_scarlett_master.exe" if "%VICTORY_GAME_DIR%"=="%~dp0..\GTA6.Xbox.v1.0.2.1" if exist "%~dp0..\Ref-Package\game_scarlett_master.exe" set "VICTORY_GAME_DIR=%~dp0..\Ref-Package"
if not exist "%VICTORY_GAME_DIR%\game_scarlett_master.exe" (
  echo Set VICTORY_GAME_DIR to your own dump folder containing game_scarlett_master.exe. 1>&2
  echo Example: set "VICTORY_GAME_DIR=D:\Games\MyDump" ^&^& Play-Anaconda.cmd 1>&2
  exit /b 2
)

set "runner=%~dp0target\release\victory.exe"
if not exist "%runner%" set "runner=%~dp0victory.exe"
if not exist "%runner%" (
  echo Build first with: cargo build --release --locked -p victory 1>&2
  exit /b 2
)

if not defined VICTORY_CACHE_DIR set "VICTORY_CACHE_DIR=%LOCALAPPDATA%\Anaconda\cache"
if not defined VICTORY_DATA_DIR set "VICTORY_DATA_DIR=%LOCALAPPDATA%\Anaconda\data-s"
set "settings_dir=%VICTORY_DATA_DIR%\7952987A\storage\settings"
if exist "%~dp0docs\settings-very-low.xml" if not exist "%settings_dir%\settings.xml" (
  if not exist "%settings_dir%\." mkdir "%settings_dir%"
  if exist "%settings_dir%\." copy /-Y "%~dp0docs\settings-very-low.xml" "%settings_dir%\settings.xml" <nul >nul
)

rem 1. Strict <= 4 GB VRAM & 16 GB RAM budget (512px sharp color textures, 256px BC4/BC5 aux maps, 4 MiB pool blocks, 512 KiB windows)
if not defined VICTORY_DISPLAY_MODE set "VICTORY_DISPLAY_MODE=1280x720"
if not defined VICTORY_VRAM_MB set "VICTORY_VRAM_MB=3050"
if not defined VICTORY_LEVELS_ON_DEMAND set "VICTORY_LEVELS_ON_DEMAND=1"
if not defined VICTORY_LEVELS_MIN_KB set "VICTORY_LEVELS_MIN_KB=128"
if not defined VICTORY_TILES_HEAP_MB set "VICTORY_TILES_HEAP_MB=16"
if not defined VICTORY_TILES_MAX_MB set "VICTORY_TILES_MAX_MB=256"
if not defined VICTORY_POOL_BLOCK_MB set "VICTORY_POOL_BLOCK_MB=4"
if not defined VICTORY_TEXTURE_BUDGET_MB set "VICTORY_TEXTURE_BUDGET_MB=520"
if not defined VICTORY_TEXTURE_MAX_DIM set "VICTORY_TEXTURE_MAX_DIM=512"
if not defined VICTORY_TEXTURE_MAX_DIM_AUX set "VICTORY_TEXTURE_MAX_DIM_AUX=256"
if not defined VICTORY_TEXTURE_AWAY_MS set "VICTORY_TEXTURE_AWAY_MS=2500"
if not defined VICTORY_TILES_DROP set "VICTORY_TILES_DROP=0"
if not defined VICTORY_TILES_TAIL_ALWAYS set "VICTORY_TILES_TAIL_ALWAYS=1"
if not defined VICTORY_TEXTURE_DROP set "VICTORY_TEXTURE_DROP=0"
if not defined VICTORY_RIPE_BLOCKS set "VICTORY_RIPE_BLOCKS=1"
if not defined VICTORY_WINDOW_KB set "VICTORY_WINDOW_KB=512"
if not defined VICTORY_WINDOW_TAILS set "VICTORY_WINDOW_TAILS=1"
if not defined VICTORY_PLACED_NORMAL set "VICTORY_PLACED_NORMAL=1"
if not defined VICTORY_CARD_ROOM_FOR_TARGETS_MB set "VICTORY_CARD_ROOM_FOR_TARGETS_MB=1150"
if not defined VICTORY_CARD_ROOM_FOR_BUFFERS set "VICTORY_CARD_ROOM_FOR_BUFFERS=1"
if not defined VICTORY_CARD_BUFFERS_MIN_KB set "VICTORY_CARD_BUFFERS_MIN_KB=64"
if not defined VICTORY_CARD_BUFFERS_MB set "VICTORY_CARD_BUFFERS_MB=704"
if not defined VICTORY_CARD_WINDOWS_MB set "VICTORY_CARD_WINDOWS_MB=0"

rem 2. Turing/NVIDIA shader, pipeline cache & descriptor optimizations (Early-Z, Wave32 tickets, water light slots, static sampler order, DXGI tearing, 48 dead Non-RT pass skips)
if not defined VICTORY_SHADER_OPT set "VICTORY_SHADER_OPT=63"
if not defined VICTORY_EARLY_DEPTH set "VICTORY_EARLY_DEPTH=1"
if not defined VICTORY_THREAD_TICKET set "VICTORY_THREAD_TICKET=1"
if not defined VICTORY_RAW_VIEW_CLAMP set "VICTORY_RAW_VIEW_CLAMP=1"
if not defined VICTORY_WATER_TILE_SLOTS set "VICTORY_WATER_TILE_SLOTS=1"
if not defined VICTORY_SAMPLER_ORDER set "VICTORY_SAMPLER_ORDER=1"
if not defined VICTORY_PIPELINE_BOOK set "VICTORY_PIPELINE_BOOK=1"
if not defined VICTORY_LIBRARY_LOCK set "VICTORY_LIBRARY_LOCK=1"
if not defined VICTORY_LIBRARY_MAP set "VICTORY_LIBRARY_MAP=0"
if not defined VICTORY_VSYNC set "VICTORY_VSYNC=0"
if not defined VICTORY_TEARING set "VICTORY_TEARING=1"
rem Skip decal defrag + heat-haze + 41 bvh_skinning + 4 RT light-probe passes (cuts ~40 ms/frame GPU busy on GTX 1650; from Dathinel/victory-4gb via VIctory-LITE)
if not defined VICTORY_SKIP_PIPELINES set "VICTORY_SKIP_PIPELINES=02384a60fda6f2d0,731a39171b568298,6b39336022e5e663,81dc252c4d183e30,ced45910ad577dcb,2cb480030989538a,207bf7d2f14a87e6,3cf39f4495b908d0,c7aef9c89f12051f,cb90a66c7fe122aa,96d1ef386a0ddcfb,ca2c77616107b128,822e62ded676ef45,c7213dc64c67638b,d28b4922384831fe,cd34b8dd52ee5c0c,9db486cee396e315,82a2ad6d07417d36,827b309e779552d7,90a0692af4320129,9ffcaff533995118,904e7a51e3fab26c,b8e420aac4197681,dd24ff46af3ae6ee,60b09004fef7f2f1,8f9eb68d0c6dd5cf,71ab19b0a4669299,d3022ba8427bc72c,77edaab306206e9a,4518151afe8c6c09,c968414adaaeb93d,e06a21f3cea46973,b5a672a450b321e2,f16876929fa64f9f,878933b499cfa14d,75bd00da58a1615c,023439f44041b689,aff8936db59182b7,a567b9ef845fb680,409e2cddc90b6d0d,952fd529dd779b27,1a77e876755eff12,64fe9fa3cb71d57f,ce33eeaaf36bce05,cfd83392ec9ae408,3592426e3e9142d8,4a1a6cda9de2974b,14264103296aa43a"

rem 3. No hardware Ray Tracing: zero-VRAM No-RT + dynamic day/night diffuse GI + specular reflections stand-in + readable night phone
if not defined VICTORY_RT_NO_ARENAS set "VICTORY_RT_NO_ARENAS=1"
if not defined VICTORY_MEMORY_CARD_MB set "VICTORY_MEMORY_CARD_MB=0"
if not defined VICTORY_AMBIENT set "VICTORY_AMBIENT=1.0"
if not defined VICTORY_AMBIENT_ONCE set "VICTORY_AMBIENT_ONCE=1"
if not defined VICTORY_AMBIENT_SHADE set "VICTORY_AMBIENT_SHADE=0.5,0.5"
if not defined VICTORY_AMBIENT_SPECULAR set "VICTORY_AMBIENT_SPECULAR=1.0"
if not defined VICTORY_AMBIENT_FAST set "VICTORY_AMBIENT_FAST=1"
if not defined VICTORY_AMBIENT_FLOOR set "VICTORY_AMBIENT_FLOOR=0.18"
if not defined VICTORY_AMBIENT_AIR set "VICTORY_AMBIENT_AIR=1.2"

rem 4. Async Stage-2 relay, parallel landing, barrier coalescing, card steps & 6-core CPU command-list pipeline
if not defined VICTORY_HELPER_PRIORITY set "VICTORY_HELPER_PRIORITY=1"
if not defined VICTORY_THIN set "VICTORY_THIN=1"
if not defined VICTORY_JOIN_PARTS set "VICTORY_JOIN_PARTS=12"
if not defined VICTORY_TEXTURE_NO_WAIT set "VICTORY_TEXTURE_NO_WAIT=1"
if not defined VICTORY_UPLOAD_AHEAD set "VICTORY_UPLOAD_AHEAD=1"
if not defined VICTORY_RECHECK_SOON set "VICTORY_RECHECK_SOON=0"
if not defined VICTORY_RELAY set "VICTORY_RELAY=2"
if not defined VICTORY_RELAY_COPY set "VICTORY_RELAY_COPY=1"
if not defined VICTORY_PLACED_ORDER set "VICTORY_PLACED_ORDER=1"
if not defined VICTORY_LAND_SKIP set "VICTORY_LAND_SKIP=1"
if not defined VICTORY_LAND_THREADS set "VICTORY_LAND_THREADS=6"
if not defined VICTORY_WIDE_BACK set "VICTORY_WIDE_BACK=1"
if not defined VICTORY_WIDE_MERGE set "VICTORY_WIDE_MERGE=1"
if not defined VICTORY_CARD_REHASH_RUNS set "VICTORY_CARD_REHASH_RUNS=1"
if not defined VICTORY_JOIN_COPIES set "VICTORY_JOIN_COPIES=1"
if not defined VICTORY_JOIN_BARRIERS set "VICTORY_JOIN_BARRIERS=0"
if not defined VICTORY_INDIRECT_WINDOW set "VICTORY_INDIRECT_WINDOW=1"
if not defined VICTORY_CARD_STEPS set "VICTORY_CARD_STEPS=2"
if not defined VICTORY_INDIRECT_BATCH set "VICTORY_INDIRECT_BATCH=2"
if not defined VICTORY_MAP_THREADS set "VICTORY_MAP_THREADS=1"
if not defined VICTORY_CARD_AWAKE set "VICTORY_CARD_AWAKE=1"
if not defined VICTORY_SHOW_AFTER set "VICTORY_SHOW_AFTER=1"

rem 5. Series S Temporal TAAU and real-FPS measurement. Set VICTORY_FRAME_GEN=2 to re-enable interpolation.
if not defined VICTORY_FSR_TAAU set "VICTORY_FSR_TAAU=1"
if not defined VICTORY_FSR_SCALE set "VICTORY_FSR_SCALE=1.50"
if not defined VICTORY_FSR_SHARPEN set "VICTORY_FSR_SHARPEN=0.25"
if not defined VICTORY_FRAME_GEN set "VICTORY_FRAME_GEN=0"
if not defined VICTORY_FPS_HUD set "VICTORY_FPS_HUD=mini"
if not defined VICTORY_INPUT_GLYPHS set "VICTORY_INPUT_GLYPHS=off"

if not defined VICTORY_LOG if not defined RUST_LOG set "VICTORY_LOG=warn,victory_gpu::performance=info,victory_gpu::ambient=info,victory_gpu::tiles=info"

"%runner%" run "%VICTORY_GAME_DIR%\game_scarlett_master.exe" --console series-s --execute
exit /b %errorlevel%
