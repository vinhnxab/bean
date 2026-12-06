#!/bin/bash
# Setup script for local PostgreSQL development database

set -e

# Màu output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

echo -e "${YELLOW}Bean Database Setup${NC}"

# Check if Docker is available
if ! command -v docker &> /dev/null; then
    echo -e "${RED}Error: Docker is not installed${NC}"
    exit 1
fi

# Check if docker-compose is available
if ! command -v docker-compose &> /dev/null; then
    echo -e "${RED}Error: docker-compose is not installed${NC}"
    exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(dirname "$SCRIPT_DIR")"
COMPOSE_FILE="$REPO_ROOT/docker-compose.dev.yml"

# Start database container
echo -e "${YELLOW}Starting PostgreSQL container...${NC}"
docker-compose -f "$COMPOSE_FILE" up -d postgres

# Wait for database to be ready
echo -e "${YELLOW}Waiting for database to be ready...${NC}"
sleep 5

# Check database connection
echo -e "${YELLOW}Checking database connection...${NC}"
PGPASSWORD=bean_dev_password psql -h localhost -U bean -d bean -c "SELECT 1" > /dev/null 2>&1 || {
    echo -e "${RED}Failed to connect to database${NC}"
    exit 1
}

echo -e "${GREEN}✓ Database is ready${NC}"

# Set DATABASE_URL environment variable
export DATABASE_URL="postgresql://bean:bean_dev_password@localhost:5432/bean"

echo -e "${GREEN}✓ Setup complete!${NC}"
echo -e "${YELLOW}DATABASE_URL=${DATABASE_URL}${NC}"

# Save to .env file for convenience
echo "DATABASE_URL=$DATABASE_URL" > "$REPO_ROOT/.env.local"
echo -e "${GREEN}✓ Saved DATABASE_URL to .env.local${NC}"
