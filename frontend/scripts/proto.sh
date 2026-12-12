set -eu

mkdir -p src/lib/proto
exec protoc \
  --plugin=protoc-gen-ts=./node_modules/.bin/protoc-gen-ts \
  --ts_out src/lib/proto \
  --ts_opt client_grpc1,long_type_number \
  --proto_path ../proto \
  ../proto/garimpo/v1/garimpo.proto \
  ../proto/garimpo/admin/v1/admin.proto
