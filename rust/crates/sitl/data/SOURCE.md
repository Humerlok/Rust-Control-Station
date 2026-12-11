# Sources of the embedded data

`default_params/*.parm` are copied unchanged from ArduPilot
(`Tools/autotest/default_params/`, https://github.com/ArduPilot/ardupilot, GPL-3.0-or-later),
master at commit `2def6cfed0e54ea0f738b333c858d1308cbfd721`. They are the files `sim_vehicle.py`
passes to `--defaults` for each copter frame (see `Tools/autotest/pysim/vehicleinfo.py`); the
frame table in `src/frames.rs` lists which files each frame stacks.

The motor angles and spin directions in `src/frames.rs` come from the frame templates in
`libraries/SITL/SIM_Frame.cpp` of the same repository.
