-- _G.preload_library = hook(rva(0x192f90), "void* (__stdcall*) (char*, char*)", function(func,a,b)
--     -- local b = cstr(b):gsub(".pyc", ".py")
--     local res = func(a,b)
--     print("[PRELOAD]", cstr(a),cstr(b), res)
--     return res
-- end)

-- _G.pyparse = hook(rva(0x311f60), "void* (__cdecl*) (char*, void*, int, void*)", function(func, code, grammar, start, err_ret)
--     local res = func(code, grammar, start, err_ret)
--     print("[PY]", cstr(code))
--     return res
-- end)

-- _G.create_entity = hook(rva(0x2099A0), "void* (__stdcall *)(char*, float, float, float, char*)",
--     function(func, name, x, y, z, kind)
--         local msg = string.format("%s (%s) (%f, %f, %f)", cstr(name), cstr(kind), x, y, z)
--         local result = func(name, 0, 0, 0, kind)
--         print(msg,result)
--         return result
--     end
-- )

-- _G.file_exists = hook(rva(0x12fb30), "uint32_t (__thiscall*)(void*, char*)", function(func, this, name)
--     local result = func(this,name)
--     print(cstr(name),result)
--     return result
-- end)


-- patch_python({name="^[Mm]enu"}, function(name, path, code)
--     local new_code, n = code:gsub(
--         "def DrawBackMainMenu%(id%):",
--         "def DrawBackMainMenu(id):\n\treturn\n"
--     )
--     print(string.format("[patch] %s (%s): %d replacement(s)", name, path, n))
--     return new_code
-- end)


patch_python({name = "^[Mm]enu"}, function(name, path, code)
    local new_code
    local nl = code:find("\r\n", 1, true) and "\r\n" or "\n"
    local n_y2
    new_code, n_y2 = code:gsub(
        "backfunc, YStart=MainMenuYStart%)",
        "backfunc, YStart=MainMenuYStart - 45)")
    local n_y1
    new_code, n_y1 = new_code:gsub(
        "backfunc, YStart=MainMenuYStart %+ 25%)",
        "backfunc, YStart=MainMenuYStart)")
    local n_entry
    new_code, n_entry = new_code:gsub(
        '(\n([ \t]*)%[Scrap%.GetLangStr%("Menu_Multiplayer"%),"PCMenu%.MultiPlayerMenu"%],)',
        '%1' .. nl .. '%2["Mods", "Menu.ModsMenu"],'
    )
    local n_handler = 0
    if n_entry > 0 then
        new_code = new_code .. nl .. table.concat({
            "",
            "# ==== ScrapModLoader: Mods menu ====",
            "def ModsMenu(id, control):",
            "\tStartNewMenu(id)",
            "\toptions = (",
            '\t\t["No mods installed yet", "Menu.DummyFunc"],',
            '\t\t[Scrap.GetLangStr("Menu_Back"), "Menu.MainMenu"],',
            "\t)",
            '\tVerticalMenu(id, "Mods", options, "Menu.MainMenu", YStart=SubMenuYStart)',
            "\tDrawBackSubMenu(id)",
            "",
        }, nl)
        n_handler = 1
    end

    print(string.format(
        "[patch] %s (%s): yshift=%d/%d entry=%d handler=%d",
        name, path, n_y1, n_y2, n_entry, n_handler))
    return new_code
end)