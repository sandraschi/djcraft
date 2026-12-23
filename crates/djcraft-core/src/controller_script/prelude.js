// DJCraft's implementation of the script interface that Mixxx controller mappings expect:
// the global objects `engine`, `midi`, `console`, the `print` function and `ColorMapper`.
// Written for DJCraft; it contains no Mixxx code. The values and the MIDI port live on the
// Rust side, reached through `__djNative`.
(function (global) {
    var native = global.__djNative;

    // Old mappings use this; the engine does not provide it.
    if (!String.prototype.substr) {
        Object.defineProperty(String.prototype, "substr", {
            value: function (start, length) {
                var size = this.length;
                start = start === undefined ? 0 : Math.trunc(Number(start)) || 0;
                if (start < 0) {
                    start = Math.max(size + start, 0);
                }
                var count = length === undefined ? size - start : Math.trunc(Number(length)) || 0;
                return count <= 0 ? "" : String(this).slice(start, Math.min(start + count, size));
            },
            writable: true,
            configurable: true,
        });
    }

    var connections = {};
    var timers = {};
    var handlers = [];
    var nextConnection = 1;
    var nextTimer = 1;
    var settings = {};

    function slot(group, key) {
        return group + "\n" + key;
    }

    function report(what, error) {
        var text = String(error);
        if (error && error.stack) {
            text += "\n" + error.stack;
        }
        native.log("error", what + ": " + text);
    }

    // Old mappings pass a function name, or code, as text.
    function lookup(callback) {
        if (typeof callback === "function") {
            return callback;
        }
        if (typeof callback === "string") {
            try {
                var found = (0, eval)(callback);
                if (typeof found === "function") {
                    return found;
                }
            } catch (e) {
                return null;
            }
        }
        return null;
    }

    function Connection(group, key, callback) {
        this.id = nextConnection++;
        this.group = group;
        this.key = key;
        this.callback = callback;
        this.isConnected = true;
    }
    Connection.prototype.disconnect = function () {
        var list = connections[slot(this.group, this.key)] || [];
        var at = list.indexOf(this);
        if (at >= 0) {
            list.splice(at, 1);
        }
        this.isConnected = false;
        return true;
    };
    // An error in a callback is reported and does not reach the code that triggered it.
    Connection.prototype.trigger = function () {
        if (!this.isConnected) {
            return;
        }
        try {
            this.callback.call(this, native.get(this.group, this.key), this.group, this.key);
        } catch (e) {
            report("connection " + this.group + " " + this.key, e);
        }
    };

    function connect(group, key, callback) {
        group = String(group);
        key = String(key);
        if (typeof callback !== "function") {
            return undefined;
        }
        var connection = new Connection(group, key, callback);
        var name = slot(group, key);
        (connections[name] = connections[name] || []).push(connection);
        native.watch(group, key);
        return connection;
    }

    var engine = {
        getValue: function (group, key) {
            return native.get(String(group), String(key));
        },
        setValue: function (group, key, value) {
            native.set(String(group), String(key), Number(value));
        },
        getParameter: function (group, key) {
            return native.getParameter(String(group), String(key));
        },
        setParameter: function (group, key, parameter) {
            native.setParameter(String(group), String(key), Number(parameter));
        },
        getParameterForValue: function (group, key, value) {
            return native.parameterForValue(String(group), String(key), Number(value));
        },
        reset: function (group, key) {
            native.reset(String(group), String(key));
        },
        getDefaultValue: function (group, key) {
            return native.defaultValue(String(group), String(key));
        },
        getDefaultParameter: function (group, key) {
            group = String(group);
            key = String(key);
            return native.parameterForValue(group, key, native.defaultValue(group, key));
        },
        makeConnection: connect,
        makeUnbufferedConnection: connect,
        connectControl: function (group, key, callback, disconnect) {
            var found = lookup(callback);
            if (disconnect) {
                var list = connections[slot(String(group), String(key))] || [];
                list.slice().forEach(function (connection) {
                    if (!found || connection.callback === found) {
                        connection.disconnect();
                    }
                });
                return true;
            }
            if (!found) {
                native.log("warn", "connectControl: no function " + String(callback));
                return false;
            }
            return connect(group, key, found);
        },
        trigger: function (group, key) {
            var list = connections[slot(String(group), String(key))] || [];
            list.slice().forEach(function (connection) {
                connection.trigger();
            });
        },
        beginTimer: function (interval, callback, oneShot) {
            var run = callback;
            if (typeof callback === "string") {
                run = function () {
                    (0, eval)(callback);
                };
            }
            if (typeof run !== "function") {
                return 0;
            }
            var id = nextTimer++;
            timers[id] = {run: run, oneShot: !!oneShot};
            native.timerStart(id, Number(interval), !!oneShot);
            return id;
        },
        stopTimer: function (id) {
            delete timers[id];
            native.timerStop(Number(id));
        },
        scratchEnable: function (deck, intervalsPerRev, rpm, alpha, beta, ramp) {
            native.scratchEnable(Number(deck), Number(intervalsPerRev), Number(rpm), ramp !== false);
        },
        scratchTick: function (deck, interval) {
            native.scratchTick(Number(deck), Number(interval));
        },
        scratchDisable: function (deck, ramp) {
            native.scratchDisable(Number(deck), ramp !== false);
        },
        isScratching: function (deck) {
            return native.isScratching(Number(deck));
        },
        softTakeover: function () {},
        softTakeoverIgnoreNextValue: function () {},
        // No platter simulation: these stop or start the deck at once.
        brake: function (deck, activate) {
            if (activate) {
                native.set("[Channel" + deck + "]", "play", 0);
            }
        },
        spinback: function (deck, activate) {
            if (activate) {
                native.set("[Channel" + deck + "]", "play", 0);
            }
        },
        softStart: function (deck, activate) {
            if (activate) {
                native.set("[Channel" + deck + "]", "play", 1);
            }
        },
        getSetting: function (name) {
            return settings[name];
        },
        log: function (message) {
            native.log("log", String(message));
        },
    };

    var midi = {
        sendShortMsg: function (status, byte1, byte2) {
            native.midi(Number(status), Number(byte1), Number(byte2));
        },
        sendSysexMsg: function (data, length) {
            var bytes = Array.prototype.slice.call(data, 0, length === undefined ? data.length : length);
            native.midi.apply(null, bytes.map(Number));
        },
    };
    midi.send = midi.sendSysexMsg;

    function text(parts) {
        return Array.prototype.map
            .call(parts, function (part) {
                if (typeof part === "string") {
                    return part;
                }
                try {
                    var json = JSON.stringify(part);
                    return json === undefined ? String(part) : json;
                } catch (e) {
                    return String(part);
                }
            })
            .join(" ");
    }
    var console = {};
    ["log", "info", "warn", "error", "debug", "trace"].forEach(function (level) {
        console[level] = function () {
            native.log(level, text(arguments));
        };
    });
    console.assert = function (condition) {
        if (!condition) {
            native.log("error", "assertion failed: " + text(Array.prototype.slice.call(arguments, 1)));
        }
    };

    // Picks, for an RGB colour, the nearest colour a controller's pads can show.
    function ColorMapper(colors) {
        this.colors = [];
        for (var rgb in colors) {
            this.colors.push([Number(rgb), colors[rgb]]);
        }
    }
    ColorMapper.prototype.nearest = function (rgb) {
        var best = null;
        var bestDistance = Infinity;
        this.colors.forEach(function (entry) {
            var dr = ((entry[0] >> 16) & 255) - ((rgb >> 16) & 255);
            var dg = ((entry[0] >> 8) & 255) - ((rgb >> 8) & 255);
            var db = (entry[0] & 255) - (rgb & 255);
            var distance = dr * dr + dg * dg + db * db;
            if (distance < bestDistance) {
                bestDistance = distance;
                best = entry;
            }
        });
        return best;
    };
    ColorMapper.prototype.getNearestColor = function (rgb) {
        var entry = this.nearest(rgb);
        if (!entry) {
            return undefined;
        }
        return {red: (entry[0] >> 16) & 255, green: (entry[0] >> 8) & 255, blue: entry[0] & 255};
    };
    ColorMapper.prototype.getValueForNearestColor = function (rgb) {
        var entry = this.nearest(rgb);
        return entry ? entry[1] : undefined;
    };

    global.engine = engine;
    global.midi = midi;
    global.console = console;
    global.ColorMapper = ColorMapper;
    global.print = function (message) {
        native.log("log", String(message));
    };

    // Entry points for the Rust side.
    global.__dj = {
        setSetting: function (name, value) {
            settings[name] = value;
        },
        fire: function (group, key, value) {
            var list = connections[slot(group, key)];
            if (!list) {
                return;
            }
            list.slice().forEach(function (connection) {
                if (!connection.isConnected) {
                    return;
                }
                try {
                    connection.callback.call(connection, value, group, key);
                } catch (e) {
                    report("connection " + group + " " + key, e);
                }
            });
        },
        timer: function (id) {
            var timer = timers[id];
            if (!timer) {
                return;
            }
            if (timer.oneShot) {
                delete timers[id];
            }
            try {
                timer.run();
            } catch (e) {
                report("timer", e);
            }
        },
        bind: function (expression) {
            handlers.push(
                new Function(
                    "channel",
                    "control",
                    "value",
                    "status",
                    "group",
                    "return (" + expression + ")(channel, control, value, status, group);"
                )
            );
            return handlers.length - 1;
        },
        input: function (index, channel, control, value, status, group) {
            try {
                handlers[index](channel, control, value, status, group);
                return true;
            } catch (e) {
                report("input 0x" + status.toString(16) + " 0x" + control.toString(16), e);
                return false;
            }
        },
        call: function (prefix, name, first, second) {
            var owner;
            try {
                owner = prefix ? (0, eval)(prefix) : global;
            } catch (e) {
                return "missing";
            }
            if (!owner || typeof owner[name] !== "function") {
                return "missing";
            }
            try {
                owner[name](first, second);
                return "ok";
            } catch (e) {
                report(prefix + "." + name, e);
                return "failed";
            }
        },
    };
})(globalThis);
