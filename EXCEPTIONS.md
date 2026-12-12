# Additional permissions

Almanac is free software: you can redistribute it and/or modify it under the terms of the GNU
General Public License as published by the Free Software Foundation, either version 3 of the
License, or (at your option) any later version. The full text is in `LICENSE`. It comes with
no warranty.

Copyright (c) 2026 Ray3

The permissions below are additional permissions under section 7 of the GNU General Public
License, version 3. "Almanac" here means the operating system, its simulator and SDK, the Rust
SDK, Almanac Studio, Almanac Desktop and the Almanac apps. Parts by others keep their own
licences (the submodules, `third_party/`, and what each repository's documents list).

## 1. Radio libraries

"The Radio Libraries" are BTstack (by BlueKitchen GmbH) and cyw43-driver (by George Robotics
Pty Ltd), including the firmware and configuration data for the CYW43439 that comes with
cyw43-driver, and modified versions of them.

If you modify Almanac, or any covered work, by linking or combining it with the Radio
Libraries, the licensors of Almanac grant you additional permission to convey the resulting
work. The Corresponding Source for a non-source form of such a combination need not include
the source code of the Radio Libraries.

This permission is only about Almanac's own licence. It gives you no rights to the Radio
Libraries: their own licences say what you may do with them, and on which hardware.

## 2. Apps and plugins

An "App" is a program, or a plugin for Almanac Studio, that uses Almanac only through the
interfaces meant for that: the functions, types and values in `sdk/include/`, the Lua functions
of the SDK and of Studio's plugins, the Rust SDK's public interface, the messages between
Studio and a plugin's helper program, and the formats of packages.

"SDK Material" is, whether changed or not:

- the files in `sdk/include/`, `sdk/native/`, `sdk/templates/` and `sdk/examples/`, and the code
  shown in the SDK's guide;
- the Rust SDK's `pda` and `pda-sys` crates, its examples, and the project files that
  `cargo pda new` makes;
- Studio's project and plugin templates, its plugin examples, and all code that Studio
  generates for an App.

The licensors of Almanac grant you additional permission to convey an App under terms of your
choice, also for money and without its source, even though it contains or is linked with SDK
Material.

This permission does not cover the rest of Almanac: conveying a changed version of the
operating system, the SDK itself, Studio, Desktop or an Almanac app (such as those in the
Almanac-Apps repository) stays under the GNU General Public License.

## Removing these permissions

As section 7 of the License says, you may remove these additional permissions from your copy,
or from parts of it, when you convey it. Contributions to Almanac are made under the License
together with these permissions.
