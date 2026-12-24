-- Auto-skip the Philips CD-i Home menu AND fast-forward through the 1x CD-ROM
-- data load: click "PLAY CD-I" at frame 1550, then restore normal speed at
-- frame 2800 right as the interactive SELECT MODE menu appears.
local f_btn = manager.machine.ioport.ports[":MOUSEBTN"].fields["Button 1"]
local n = 0
local done = false

emu.register_frame_done(function()
    if done then return end
    n = n + 1
    if n == 1 then
        manager.machine.video.throttled = false
    elseif n == 1550 then
        f_btn:set_value(1)
    elseif n == 1556 then
        f_btn:set_value(0)
    elseif n == 2800 then
        manager.machine.video.throttled = true
        done = true
    end
end)
