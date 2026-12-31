// Experimental WebGL2 bridge for the M0 render probe. No emulated GPU results.
(() => {
    'use strict';
    const native = __blitz_canvas;
    const fallback = HTMLElement.prototype.getContext;
    const contexts = new WeakMap();
    const canvases2D = new WeakSet();
    const gl = {
        SAMPLER_2D_SHADOW: 0x8b62, SAMPLER_CUBE_SHADOW: 0x8dc5, SAMPLER_2D_ARRAY_SHADOW: 0x8dc4,
        NO_ERROR: 0, INVALID_ENUM: 0x500, INVALID_VALUE: 0x501, INVALID_OPERATION: 0x502,
        COLOR_BUFFER_BIT: 0x4000, DEPTH_BUFFER_BIT: 0x100, STENCIL_BUFFER_BIT: 0x400,
        POINTS: 0, LINES: 1, LINE_LOOP: 2, LINE_STRIP: 3, TRIANGLES: 4,
        TRIANGLE_STRIP: 5, TRIANGLE_FAN: 6, ZERO: 0, ONE: 1,
        SRC_COLOR: 0x300, ONE_MINUS_SRC_COLOR: 0x301, SRC_ALPHA: 0x302,
        ONE_MINUS_SRC_ALPHA: 0x303, DST_ALPHA: 0x304, ONE_MINUS_DST_ALPHA: 0x305,
        DST_COLOR: 0x306, ONE_MINUS_DST_COLOR: 0x307, SRC_ALPHA_SATURATE: 0x308,
        CONSTANT_COLOR: 0x8001, ONE_MINUS_CONSTANT_COLOR: 0x8002,
        CONSTANT_ALPHA: 0x8003, ONE_MINUS_CONSTANT_ALPHA: 0x8004,
        FUNC_ADD: 0x8006, MIN: 0x8007, MAX: 0x8008, FUNC_SUBTRACT: 0x800a,
        FUNC_REVERSE_SUBTRACT: 0x800b, FRONT: 0x404, BACK: 0x405, FRONT_AND_BACK: 0x408,
        CW: 0x900, CCW: 0x901, CULL_FACE: 0xb44, BLEND: 0xbe2, STENCIL_TEST: 0xb90,
        DEPTH_TEST: 0xb71, POLYGON_OFFSET_FILL: 0x8037, SAMPLE_ALPHA_TO_COVERAGE: 0x809e,
        SCISSOR_TEST: 0xc11, SCISSOR_BOX: 0xc10, VIEWPORT: 0xba2,
        NEVER: 0x200, LESS: 0x201, EQUAL: 0x202, LEQUAL: 0x203, GREATER: 0x204,
        NOTEQUAL: 0x205, GEQUAL: 0x206, ALWAYS: 0x207, KEEP: 0x1e00,
        BYTE: 0x1400, UNSIGNED_BYTE: 0x1401, SHORT: 0x1402, UNSIGNED_SHORT: 0x1403,
        INT: 0x1404, UNSIGNED_INT: 0x1405, FLOAT: 0x1406, HALF_FLOAT: 0x140b,
        FLOAT_VEC2: 0x8b50, FLOAT_VEC3: 0x8b51, FLOAT_VEC4: 0x8b52,
        FLOAT_MAT2: 0x8b5a, FLOAT_MAT3: 0x8b5b, FLOAT_MAT4: 0x8b5c,
        ARRAY_BUFFER: 0x8892, ELEMENT_ARRAY_BUFFER: 0x8893, UNIFORM_BUFFER: 0x8a11,
        STATIC_DRAW: 0x88e4, DYNAMIC_DRAW: 0x88e8, STREAM_DRAW: 0x88e0,
        FRAMEBUFFER: 0x8d40, DRAW_FRAMEBUFFER: 0x8ca9, READ_FRAMEBUFFER: 0x8ca8,
        COLOR_ATTACHMENT0: 0x8ce0, COLOR: 0x1800, RGBA: 0x1908,
        TEXTURE_2D: 0xde1, TEXTURE_3D: 0x806f, TEXTURE_CUBE_MAP: 0x8513,
        TEXTURE_CUBE_MAP_POSITIVE_X: 0x8515, TEXTURE_2D_ARRAY: 0x8c1a,
        TEXTURE0: 0x84c0, TEXTURE_MIN_FILTER: 0x2801, TEXTURE_MAG_FILTER: 0x2800,
        REPEAT: 0x2901, CLAMP_TO_EDGE: 0x812f, MIRRORED_REPEAT: 0x8370,
        NEAREST_MIPMAP_NEAREST: 0x2700, LINEAR_MIPMAP_NEAREST: 0x2701,
        NEAREST_MIPMAP_LINEAR: 0x2702, LINEAR_MIPMAP_LINEAR: 0x2703,
        NEAREST: 0x2600, LINEAR: 0x2601, PACK_ALIGNMENT: 0xd05, UNPACK_ALIGNMENT: 0xcf5,
        VERSION: 0x1f02, SHADING_LANGUAGE_VERSION: 0x8b8c, VENDOR: 0x1f00, RENDERER: 0x1f01,
        MAX_TEXTURE_IMAGE_UNITS: 0x8872, MAX_VERTEX_TEXTURE_IMAGE_UNITS: 0x8b4c,
        MAX_TEXTURE_SIZE: 0xd33, MAX_CUBE_MAP_TEXTURE_SIZE: 0x851c, MAX_VERTEX_ATTRIBS: 0x8869,
        MAX_VERTEX_UNIFORM_VECTORS: 0x8dfb, MAX_VARYING_VECTORS: 0x8dfc,
        MAX_FRAGMENT_UNIFORM_VECTORS: 0x8dfd, MAX_SAMPLES: 0x8d57, SAMPLES: 0x80a9,
        MAX_UNIFORM_BUFFER_BINDINGS: 0x8a2f, MAX_COMBINED_TEXTURE_IMAGE_UNITS: 0x8b4d,
        VERTEX_SHADER: 0x8b31, FRAGMENT_SHADER: 0x8b30,
        LOW_FLOAT: 0x8df0, MEDIUM_FLOAT: 0x8df1, HIGH_FLOAT: 0x8df2,
        COMPILE_STATUS: 0x8b81, LINK_STATUS: 0x8b82, VALIDATE_STATUS: 0x8b83,
        ACTIVE_UNIFORMS: 0x8b86, ACTIVE_ATTRIBUTES: 0x8b89,
    };

    function invoke(ctx, method, args) {
        const values = args.map(value => {
            if (value === undefined || (typeof value === 'number' && !Number.isFinite(value))) {
                throw new TypeError('Invalid argument to gl.' + method);
            }
            return ArrayBuffer.isView(value) ? Array.from(value) : value;
        });
        const reply = native(ctx.canvas, JSON.stringify({op: 'gl', method, args: values}));
        const result = JSON.parse(reply);
        if (result && result.error !== undefined) throw new Error('gl.' + method + ': ' + result.error);
        return result;
    }

    // Preserve the view's byte range and native endianness, including for subarrays.
    function bytes(view) {
        if (view instanceof ArrayBuffer) return Array.from(new Uint8Array(view));
        if (!ArrayBuffer.isView(view)) throw new TypeError('Expected a buffer or buffer view');
        return Array.from(new Uint8Array(view.buffer, view.byteOffset, view.byteLength));
    }

    class WebGL2RenderingContext {
        constructor(key, canvas) {
            if (key !== contexts) throw new TypeError('Illegal constructor');
            Object.defineProperty(this, 'canvas', {value: canvas});
        }
        get drawingBufferWidth() { return this.canvas.width; }
        get drawingBufferHeight() { return this.canvas.height; }
        getExtension() { return null; }
        getSupportedExtensions() { return []; }
        getParameter(pname) {
            const value = invoke(this, 'getParameter', [pname]);
            if (pname === gl.SCISSOR_BOX || pname === gl.VIEWPORT) {
                if (!Array.isArray(value) || value.length !== 4) throw new Error('Invalid GL rectangle');
                return new Int32Array(value);
            }
            return value;
        }
        getUniformLocation(program, name) {
            const location = invoke(this, 'getUniformLocation', [program, name]);
            return location === -1 ? null : location;
        }
        bufferData(target, data, usage) {
            if (arguments.length !== 3) throw new Error('Unsupported gl.bufferData overload');
            return invoke(this, 'bufferData', [target, bytes(data), usage]);
        }
    }

    const proto = WebGL2RenderingContext.prototype;
    Object.assign(proto, gl);
    Object.assign(WebGL2RenderingContext, gl);

    for (const method of ['texImage2D', 'texImage3D']) {
        proto[method] = function (...args) {
            const dimensions = method === 'texImage2D' ? 2 : 3;
            const index = 6 + dimensions;
            if (args.length !== index + 1 || args.slice(3, 3 + dimensions).some(n => n !== 1) ||
                args[index - 3] !== 0 || args[index - 2] !== gl.RGBA || args[index - 1] !== gl.UNSIGNED_BYTE) {
                throw new Error('Unsupported gl.' + method + ' upload');
            }
            args[index] = bytes(args[index]);
            if (args[index].length !== 4) throw new Error('Expected one RGBA pixel');
            return invoke(this, method, args);
        };
    }
    for (const method of ['createFramebuffer', 'createTexture', 'createBuffer', 'createVertexArray', 'createProgram', 'createShader']) {
        proto[method] = function (...args) {
            const id = invoke(this, method, args);
            if (!Number.isInteger(id) || id <= 0) throw new Error('gl.' + method + ' failed');
            return id;
        };
    }
    const methods = [
        'attachShader', 'bindAttribLocation', 'bindBuffer', 'bindTexture', 'bindVertexArray',
        'clear', 'clearColor', 'clearDepth', 'clearStencil', 'colorMask',
        'compileShader', 'cullFace', 'deleteShader', 'depthFunc', 'depthMask',
        'disable', 'drawElements', 'enable', 'enableVertexAttribArray', 'frontFace',
        'getActiveAttrib', 'getActiveUniform', 'getAttribLocation', 'getContextAttributes', 'getProgramInfoLog',
        'getProgramParameter', 'getShaderInfoLog', 'getShaderPrecisionFormat', 'linkProgram', 'shaderSource',
        'stencilMask', 'texParameteri', 'uniform1f', 'uniformMatrix3fv', 'uniformMatrix4fv',
        'useProgram', 'vertexAttribPointer',
    ];
    for (const method of methods) {
        proto[method] = function (...args) { return invoke(this, method, args); };
    }

    globalThis.WebGL2RenderingContext = WebGL2RenderingContext;
    HTMLElement.prototype.getContext = function (type, options) {
        if (this.tagName !== 'CANVAS') throw new TypeError('getContext requires a canvas');
        if (String(type) !== 'webgl2') {
            if (contexts.has(this)) return null;
            const other = fallback.call(this, type, options);
            if (other) canvases2D.add(this);
            return other;
        }
        if (canvases2D.has(this)) return null;
        if (!contexts.has(this)) {
            contexts.set(this, new Proxy(new WebGL2RenderingContext(contexts, this), {
                get(target, key, receiver) {
                    if (typeof key === 'string' && !(key in target)) {
                        throw new Error('Unsupported WebGL2 API: ' + key);
                    }
                    return Reflect.get(target, key, receiver);
                },
            }));
        }
        return contexts.get(this);
    };
})();
