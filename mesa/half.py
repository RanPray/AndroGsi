"""half.py <Mesa's sources>: HyperOS draws its glass in 16-bit numbers of two extensions that Mesa does not have in OpenGL ES, and its home
screen ends without them. Its shaders say so themselves, in an #error; here that line gives them 32-bit numbers under the same names."""
import sys
p = sys.argv[1] + '/src/mesa/main/shaderapi.c'; s = open(p).read()
end = '   set_shader_source(sh, source, original_blake3);\n\n   free(offsets);\n'
assert s.count(end) == 1
names = ['float16_t float'] + [f'f16{t}{n} {t}{n}' for t in ('vec', 'mat') for n in (2, 3, 4)]
wide = ''.join(f'#define {n}\\n' for n in names)
open(p, 'w').write(s.replace(end, f'''   static const char none[] = "#error No extension available for FP16.", wide[] = "{wide}";
   char *at = strstr(source, none), *whole = at ? malloc(strlen(source) + sizeof(wide)) : NULL;
   if (whole) {{
      sprintf(whole, "%.*s%s%s", (int)(at - source), source, wide, at + sizeof(none) - 1);
      free(source);
      source = whole;
   }}
''' + end))
